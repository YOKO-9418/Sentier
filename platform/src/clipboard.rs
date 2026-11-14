//! Presse-papiers Windows (texte Unicode uniquement).
//!
//! Le terminal n'y écrit que sur action explicite (Ctrl+Maj+C) ; aucun
//! secret n'y est jamais placé par l'application.

use std::thread::sleep;
use std::time::Duration;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};

/// CF_UNICODETEXT.
const CF_UNICODETEXT: u32 = 13;
/// Texte lu au plus (caractères UTF-16).
const MAX_CHARS: usize = 8 * 1024 * 1024;

/// Ouvre le presse-papiers (quelques essais : un autre programme peut le tenir).
struct Opened;
impl Opened {
    fn open() -> Option<Self> {
        for _ in 0..10 {
            // SAFETY: ouverture sans fenêtre propriétaire ; fermée par Drop.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Opened);
            }
            sleep(Duration::from_millis(10));
        }
        None
    }
}
impl Drop for Opened {
    fn drop(&mut self) {
        // SAFETY: le presse-papiers a été ouvert par ce thread.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Lit le texte du presse-papiers.
pub fn get_text() -> Option<String> {
    // SAFETY: simple interrogation du format disponible.
    if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) }.is_err() {
        return None;
    }
    let _g = Opened::open()?;
    // SAFETY: presse-papiers ouvert ; le handle reste à son propriétaire.
    let h = unsafe { GetClipboardData(CF_UNICODETEXT) }.ok()?;
    let hg = HGLOBAL(h.0);
    // SAFETY: handle de mémoire globale valide pendant l'ouverture.
    let size = unsafe { GlobalSize(hg) };
    // SAFETY: verrouillage pour lecture, déverrouillé ci-dessous.
    let p = unsafe { GlobalLock(hg) }.cast::<u16>();
    if p.is_null() {
        return None;
    }
    let max = (size / 2).min(MAX_CHARS);
    // SAFETY: au plus `size` octets lisibles à `p`.
    let slice = unsafe { std::slice::from_raw_parts(p, max) };
    let len = slice.iter().position(|c| *c == 0).unwrap_or(max);
    let s = String::from_utf16_lossy(slice.get(..len).unwrap_or(&[]));
    // SAFETY: verrouillé ci-dessus.
    let _ = unsafe { GlobalUnlock(hg) };
    Some(s)
}

/// Remplace le contenu du presse-papiers par `text`.
pub fn set_text(text: &str) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len().saturating_mul(2);
    let Some(_g) = Opened::open() else { return false };
    // SAFETY: allocation globale déplaçable pour le presse-papiers.
    let Ok(hg) = (unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) }) else { return false };
    // SAFETY: mémoire allouée ci-dessus, de `bytes` octets.
    let p = unsafe { GlobalLock(hg) }.cast::<u16>();
    if p.is_null() {
        // SAFETY: mémoire non transmise : libérée par nous.
        let _ = unsafe { GlobalFree(Some(hg)) };
        return false;
    }
    // SAFETY: copie de `wide.len()` caractères dans une zone de même taille.
    unsafe { std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len()) };
    // SAFETY: déverrouillage avant transfert de propriété.
    let _ = unsafe { GlobalUnlock(hg) };
    // SAFETY: presse-papiers ouvert par ce thread (EmptyClipboard) ; SetClipboardData :
    // handle global valide et déverrouillé, le système en devient propriétaire en cas de succès.
    let ok = unsafe { EmptyClipboard() }.is_ok()
        && unsafe { SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hg.0))) }.is_ok();
    if !ok {
        // SAFETY: transfert échoué : la mémoire nous appartient encore.
        let _ = unsafe { GlobalFree(Some(hg)) };
    }
    ok
}
