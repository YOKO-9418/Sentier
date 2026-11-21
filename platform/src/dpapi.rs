//! Chiffrement DPAPI, portée utilisateur courant, sans aucune interface
//! (`CRYPTPROTECT_UI_FORBIDDEN`).

use sshclient_core::ports::{SecretStore, StoreError};
use sshclient_core::secret::SecretBytes;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

/// Taille maximale d'un blob accepté (un blob DPAPI de passphrase fait < 1 Kio).
const MAX_BLOB: usize = 64 * 1024;

#[derive(Debug, Default, Clone, Copy)]
pub struct DpapiStore;

fn blob_in(data: &[u8]) -> Result<CRYPT_INTEGER_BLOB, String> {
    let len = u32::try_from(data.len())
        .map_err(|_| sshclient_core::display::tr("données trop volumineuses", "data too large").to_owned())?;
    // DPAPI ne modifie pas l'entrée malgré le pointeur `*mut` de la structure.
    Ok(CRYPT_INTEGER_BLOB { cbData: len, pbData: data.as_ptr().cast_mut() })
}

/// Copie la sortie allouée par DPAPI puis l'efface et la libère.
///
/// SAFETY (appelant) : `out` doit provenir d'un appel DPAPI réussi.
unsafe fn take_output(out: &CRYPT_INTEGER_BLOB) -> Vec<u8> {
    let len = usize::try_from(out.cbData).unwrap_or(0);
    let mut v = Vec::new();
    if !out.pbData.is_null() && len > 0 {
        // SAFETY: DPAPI garantit `cbData` octets valides à `pbData`.
        let s = unsafe { std::slice::from_raw_parts_mut(out.pbData, len) };
        v.extend_from_slice(s);
        // Effacement de la copie système avant libération.
        for b in s.iter_mut() {
            // SAFETY: écriture volatile dans une zone valide et exclusive.
            unsafe { std::ptr::write_volatile(b, 0) };
        }
    }
    if !out.pbData.is_null() {
        // SAFETY: mémoire allouée par DPAPI avec LocalAlloc, libérée une seule fois.
        let _ = unsafe { LocalFree(Some(HLOCAL(out.pbData.cast()))) };
    }
    v
}

impl SecretStore for DpapiStore {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, StoreError> {
        let input = blob_in(plain).map_err(StoreError::Protect)?;
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: `input` pointe sur `plain` (vivant pendant l'appel) ; `out`
        // est une structure locale remplie par l'API.
        unsafe { CryptProtectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) }
            .map_err(|e| StoreError::Protect(e.message()))?;
        // SAFETY: appel réussi ci-dessus.
        Ok(unsafe { take_output(&out) })
    }

    fn unprotect(&self, blob: &[u8]) -> Result<SecretBytes, StoreError> {
        if blob.is_empty() || blob.len() > MAX_BLOB {
            return Err(StoreError::Unprotect(
                sshclient_core::display::tr("blob de taille invalide", "blob of invalid size").into(),
            ));
        }
        let input = blob_in(blob).map_err(StoreError::Unprotect)?;
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: idem `protect`.
        unsafe { CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) }
            .map_err(|e| StoreError::Unprotect(e.message()))?;
        // SAFETY: appel réussi ci-dessus.
        Ok(SecretBytes::new(unsafe { take_output(&out) }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_garbage() {
        let s = DpapiStore;
        let blob = s.protect(b"passphrase de test").unwrap();
        assert!(!blob.windows(10).any(|w| w == b"passphrase"));
        assert_eq!(s.unprotect(&blob).unwrap().expose(), b"passphrase de test");
        assert!(s.unprotect(b"pas un blob dpapi").is_err());
        assert!(s.unprotect(&[]).is_err());
        let mut altered = blob.clone();
        if let Some(b) = altered.last_mut() {
            *b ^= 0xff;
        }
        assert!(s.unprotect(&altered).is_err());
    }

    /// V5.2 D : message d'erreur en anglais selon la langue du fil.
    #[test]
    fn error_text_follows_thread_language() {
        use sshclient_core::display::{set_thread_override, Lang, LangPref, Prefs};
        set_thread_override(Some(Prefs { lang: LangPref::EnUs, ..Prefs::default() }.resolve(Lang::EnUs)));
        let en = DpapiStore.unprotect(&[]).err().map(|e| e.to_string());
        set_thread_override(None);
        assert_eq!(en.as_deref(), Some("decryption failed: blob of invalid size"));
        let fr = DpapiStore.unprotect(&[]).err().map(|e| e.to_string());
        assert_eq!(fr.as_deref(), Some("déchiffrement impossible : blob de taille invalide"));
    }
}
