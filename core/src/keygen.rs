//! Clés SSH (V2-F5) : génération ed25519 dans le processus (crate
//! `ssh-key`, format OpenSSH, KDF bcrypt standard si passphrase) et
//! installation de la clé publique sur un serveur par un script `sh` FIXE.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use rand_core::UnwrapErr;
use ssh_key::{Algorithm, HashAlg, LineEnding, PrivateKey};

use crate::display::tr;
use crate::secret::SecretString;
use crate::tr_fmt;

/// Nom de fichier de clé : `^[A-Za-z0-9._-]{1,64}$`, sans `.` ni `-` initial.
pub fn validate_key_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    let ok = !n.is_empty()
        && n.len() <= 64
        && !n.starts_with('.')
        && !n.starts_with('-')
        && n.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if !ok {
        return Err(tr(
            "nom de fichier : lettres, chiffres, « . _ - » (64 au plus, sans . ni - initial)",
            "file name: letters, digits, “. _ -” (64 at most, no leading . or -)",
        )
        .into());
    }
    if n.to_lowercase().ends_with(".pub") || n.to_lowercase().ends_with(".ppk") {
        return Err(tr(
            "nom de fichier : extension .pub/.ppk interdite",
            "file name: .pub/.ppk extension not allowed",
        )
        .into());
    }
    // Noms réservés par Windows (`nul`, `com1.txt`…) et point final (retiré par Windows).
    crate::sftp::names::safe_local_name(n).map_err(|e| e.to_string())
}

/// Commentaire nettoyé : `[A-Za-z0-9._@+-]`, 64 caractères au plus.
pub fn clean_comment(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric() || "._@+-".contains(*c)).take(64).collect()
}

/// Paire générée (la clé privée reste dans un `SecretString`).
pub struct Generated {
    pub private_openssh: SecretString,
    pub public_line: String,
    pub fingerprint: String,
}

impl std::fmt::Debug for Generated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Generated").field("fingerprint", &self.fingerprint).finish()
    }
}

/// Génère une clé ed25519. Passphrase vide ou absente → clé non chiffrée.
pub fn generate(comment: &str, passphrase: Option<&SecretString>) -> Result<Generated, String> {
    let mut rng = UnwrapErr(getrandom::SysRng);
    let mut key = PrivateKey::random(&mut rng, Algorithm::Ed25519)
        .map_err(|e| tr_fmt!("génération : {e}", "generation: {e}"))?;
    key.set_comment(clean_comment(comment));
    let public_line =
        key.public_key().to_openssh().map_err(|e| tr_fmt!("clé publique : {e}", "public key: {e}"))?;
    let fingerprint = key.public_key().fingerprint(HashAlg::Sha256).to_string();
    let key = match passphrase.filter(|p| !p.is_empty()) {
        Some(p) => key
            .encrypt(&mut rng, p.expose().as_bytes())
            .map_err(|e| tr_fmt!("chiffrement : {e}", "encryption: {e}"))?,
        None => key,
    };
    let pem = key.to_openssh(LineEnding::LF).map_err(|e| tr_fmt!("encodage : {e}", "encoding: {e}"))?;
    // `pem` (Zeroizing) est effacé à la destruction ; copie dans un SecretString.
    Ok(Generated { private_openssh: SecretString::from_str_copy(&pem), public_line, fingerprint })
}

/// Écrit la paire dans `dir` : `name` (privée, via `write_private` qui pose
/// une DACL limitée à l'utilisateur) et `name.pub`. Jamais d'écrasement.
pub fn write_pair(
    dir: &Path,
    name: &str,
    g: &Generated,
    write_private: &dyn Fn(&Path, &[u8]) -> io::Result<()>,
) -> Result<(PathBuf, PathBuf), String> {
    let name = validate_key_name(name)?;
    let private = dir.join(&name);
    let public = dir.join(format!("{name}.pub"));
    if private.exists() || public.exists() {
        return Err(tr_fmt!(
            "« {name} » ou « {name}.pub » existe déjà : aucun écrasement",
            "“{name}” or “{name}.pub” already exists: nothing overwritten"
        ));
    }
    std::fs::create_dir_all(dir).map_err(|e| tr_fmt!("dossier ssh : {e}", "ssh folder: {e}"))?;
    write_private(&private, g.private_openssh.expose().as_bytes())
        .map_err(|e| tr_fmt!("clé privée : {e}", "private key: {e}"))?;
    let r = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&public)
        .and_then(|mut f| f.write_all(format!("{}\n", g.public_line).as_bytes()));
    if let Err(e) = r {
        let _ = std::fs::remove_file(&private);
        return Err(tr_fmt!("clé publique : {e}", "public key: {e}"));
    }
    Ok((private, public))
}

/// Ligne de clé publique acceptée pour l'installation :
/// `^ssh-ed25519 [A-Za-z0-9+/=]{1,200}( [A-Za-z0-9._@+-]{0,64})?$`.
pub fn validate_public_line(line: &str) -> Result<String, String> {
    let line = line.trim_end_matches(['\r', '\n']);
    let err = || {
        tr(
            "clé publique refusée : seule une ligne « ssh-ed25519 AAAA… [commentaire] » simple est acceptée",
            "public key rejected: only a simple “ssh-ed25519 AAAA… [comment]” line is accepted",
        )
        .to_owned()
    };
    let rest = line.strip_prefix("ssh-ed25519 ").ok_or_else(err)?;
    let (b64, comment) = match rest.split_once(' ') {
        Some((b, c)) => (b, Some(c)),
        None => (rest, None),
    };
    if b64.is_empty()
        || b64.len() > 200
        || !b64.chars().all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c))
    {
        return Err(err());
    }
    if let Some(c) = comment {
        if c.len() > 64 || !c.chars().all(|c| c.is_ascii_alphanumeric() || "._@+-".contains(c)) {
            return Err(err());
        }
    }
    // Décodage réel : la ligne doit être une clé ed25519 valide.
    ssh_key::PublicKey::from_openssh(line).map_err(|_| err())?;
    Ok(line.to_owned())
}

/// Empreinte SHA256 d'une ligne de clé publique (vide si illisible).
pub fn fingerprint_of_line(line: &str) -> String {
    ssh_key::PublicKey::from_openssh(line.trim())
        .map(|k| k.fingerprint(HashAlg::Sha256).to_string())
        .unwrap_or_default()
}

/// Échappement `sh` : entre apostrophes, apostrophe → `'\''`.
pub fn sh_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Script d'installation FIXE et idempotent (la clé n'est jamais interpolée brute).
/// 7.1.5 (relecture R1-G) : un fichier sans saut de ligne final en reçoit un d'abord ;
/// sinon la clé se collait à la dernière ligne et les deux devenaient invalides.
pub fn install_script(public_line: &str) -> Result<String, String> {
    let k = sh_single_quote(&validate_public_line(public_line)?);
    Ok(format!(
        "umask 077; mkdir -p ~/.ssh && chmod 700 ~/.ssh && touch ~/.ssh/authorized_keys && \
         chmod 600 ~/.ssh/authorized_keys && {{ grep -qxF {k} ~/.ssh/authorized_keys || \
         {{ if tail -c 1 ~/.ssh/authorized_keys | LC_ALL=C grep -q .; then echo >> ~/.ssh/authorized_keys; fi; \
         printf '%s\\n' {k} >> ~/.ssh/authorized_keys; }}; }}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::read_key_file;
    use crate::testutil::TempDir;

    fn plain_writer(p: &Path, b: &[u8]) -> io::Result<()> {
        std::fs::OpenOptions::new().write(true).create_new(true).open(p)?.write_all(b)
    }

    #[test]
    fn generate_with_and_without_passphrase_and_reload() {
        let d = TempDir::new("keygen");
        let pass = SecretString::from_str_copy("phrase-secrete-de-test-77");
        let g = generate("moi@poste", Some(&pass)).unwrap();
        let (priv_p, pub_p) = write_pair(d.path(), "id_test", &g, &plain_writer).unwrap();
        // Rechargée par le code de chargement existant, avec la passphrase.
        let kf = read_key_file(&priv_p).unwrap();
        let k = kf.decode(Some(&pass)).unwrap();
        assert_eq!(k.public_key().fingerprint(HashAlg::Sha256).to_string(), g.fingerprint);
        assert!(kf.decode(Some(&SecretString::from_str_copy("mauvaise"))).is_err());
        assert!(kf.decode(None).is_err());
        // .pub valide, empreinte recalculée identique.
        let pubtxt = std::fs::read_to_string(&pub_p).unwrap();
        assert!(validate_public_line(pubtxt.trim()).is_ok());
        let pk = ssh_key::PublicKey::from_openssh(pubtxt.trim()).unwrap();
        assert_eq!(pk.fingerprint(HashAlg::Sha256).to_string(), g.fingerprint);
        assert!(pubtxt.trim().ends_with("moi@poste"));
        // Passphrase absente de tout fichier en clair ; clé chiffrée (bcrypt).
        for p in [&priv_p, &pub_p] {
            let raw = std::fs::read(p).unwrap();
            assert!(!raw.windows(pass.len()).any(|w| w == pass.expose().as_bytes()));
        }
        assert!(ssh_key::PrivateKey::from_openssh(std::fs::read_to_string(&priv_p).unwrap())
            .unwrap()
            .is_encrypted());
        // Sans passphrase.
        let g2 = generate("x y;$(z)", None).unwrap();
        let (p2, _) = write_pair(d.path(), "id_sans", &g2, &plain_writer).unwrap();
        assert!(read_key_file(&p2).unwrap().decode(None).is_ok());
        assert!(g2.public_line.ends_with(" xyz"), "commentaire nettoyé : {}", g2.public_line);
        // Refus d'écraser.
        assert!(write_pair(d.path(), "id_test", &g2, &plain_writer).unwrap_err().contains("existe"));
        std::fs::write(d.path().join("seul.pub"), b"x").unwrap();
        assert!(write_pair(d.path(), "seul", &g2, &plain_writer).is_err());
        assert!(!d.path().join("seul").exists());
        // Noms refusés.
        for bad in [
            "",
            "../x",
            "a/b",
            "a\\b",
            ".cache",
            "-x",
            "k.pub",
            "k.ppk",
            "é",
            &"a".repeat(65),
            "nul",
            "CON",
            "com1.txt",
            "cle.",
        ] {
            assert!(validate_key_name(bad).is_err(), "{bad}");
        }
        assert!(format!("{g:?}").contains("SHA256:") && !format!("{g:?}").contains("BEGIN"));
    }

    #[test]
    fn hostile_public_lines_refused() {
        let g = generate("c", None).unwrap();
        let good = g.public_line.clone();
        assert!(validate_public_line(&good).is_ok());
        let b64 = good.split(' ').nth(1).unwrap().to_owned();
        for bad in [
            format!("ssh-ed25519 {b64} a'b"),
            format!("ssh-ed25519 {b64} a\"b"),
            format!("ssh-ed25519 {b64} a;b"),
            format!("ssh-ed25519 {b64} $(rm)"),
            format!("ssh-ed25519 {b64}\nssh-ed25519 {b64}"),
            format!("ssh-ed25519 {b64} a b"),
            format!("ssh-rsa {b64}"),
            format!("command=\"x\" ssh-ed25519 {b64}"),
            "ssh-ed25519 AAAA".to_owned(),
            format!("ssh-ed25519 {b64}`id`"),
        ] {
            assert!(validate_public_line(&bad).is_err(), "{bad:?}");
            assert!(install_script(&bad).is_err());
        }
    }

    #[test]
    fn install_script_exact_bytes_and_escaping() {
        assert_eq!(sh_single_quote("a'b"), "'a'\\''b'");
        let g = generate("u@h", None).unwrap();
        let s = install_script(&g.public_line).unwrap();
        let k = format!("'{}'", g.public_line);
        let expect = format!(
            "umask 077; mkdir -p ~/.ssh && chmod 700 ~/.ssh && touch ~/.ssh/authorized_keys && \
             chmod 600 ~/.ssh/authorized_keys && {{ grep -qxF {k} ~/.ssh/authorized_keys || \
             {{ if tail -c 1 ~/.ssh/authorized_keys | LC_ALL=C grep -q .; then \
             echo >> ~/.ssh/authorized_keys; fi; \
             printf '%s\\n' {k} >> ~/.ssh/authorized_keys; }}; }}"
        );
        assert_eq!(s.as_bytes(), expect.as_bytes());
        assert!(!s.contains('\n') && !s.contains('"') && !s.contains('`') && !s.contains("$("));
    }

    /// 7.1.5 (relecture R1-G) : `authorized_keys` sans saut de ligne final : chaque clé
    /// garde sa ligne (avant : collées, toutes deux refusées par le serveur).
    #[cfg(unix)]
    #[test]
    fn v715_install_script_keeps_one_key_per_line() {
        let new = generate("nouvelle@cle", None).unwrap().public_line;
        let old = generate("", None).unwrap().public_line.trim_end().to_owned();
        for (before, after) in [
            (String::new(), format!("{new}\n")),
            (old.clone(), format!("{old}\n{new}\n")),
            (format!("{old}\n"), format!("{old}\n{new}\n")),
            ("# \u{e9}".to_owned(), format!("# \u{e9}\n{new}\n")),
            (new.clone(), new.clone()),
        ] {
            let d = TempDir::new("keygen-v715");
            let ak = d.path().join(".ssh/authorized_keys");
            std::fs::create_dir_all(ak.parent().unwrap()).unwrap();
            std::fs::write(&ak, &before).unwrap();
            for _ in 0..2 {
                let mut sh = std::process::Command::new("sh");
                let sh = sh.arg("-c").arg(install_script(&new).unwrap()).env("HOME", d.path());
                assert!(sh.status().unwrap().success());
                assert_eq!(std::fs::read_to_string(&ak).unwrap(), after);
            }
        }
    }

    /// 7.1.2 E : sous Unix, clé privée générée en 0600 dès la création par le
    /// rédacteur portable (`appfile::write_new_private`).
    #[cfg(unix)]
    #[test]
    fn v712_unix_private_key_0600() {
        use std::os::unix::fs::PermissionsExt;
        let d = TempDir::new("keygen-v712");
        let g = generate("test@example", None).unwrap();
        let (priv_p, _) = write_pair(d.path(), "id_v712", &g, &crate::appfile::write_new_private).unwrap();
        assert_eq!(std::fs::metadata(&priv_p).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(read_key_file(&priv_p).unwrap().decode(None).is_ok());
    }
}
