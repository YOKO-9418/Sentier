//! Nettoyage des textes venant du distant (titres) ou envoyés au distant
//! (collage), et filtre de longueur des séquences OSC.

use crate::limits::{MAX_OSC_BYTES, MAX_PASTE_BYTES, MAX_TITLE_CHARS};

/// Nettoie un titre OSC 0/2 : refusé au-delà de `MAX_OSC_BYTES`, caractères de
/// contrôle et de mise en forme retirés, `MAX_TITLE_CHARS` caractères au plus.
pub fn clean_title(raw: &str) -> Option<String> {
    if raw.len() > MAX_OSC_BYTES {
        return None;
    }
    let cleaned: String =
        raw.chars().filter(|c| !c.is_control() && !is_format_char(*c)).take(MAX_TITLE_CHARS).collect();
    let t = cleaned.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_owned())
    }
}

/// Caractères de mise en forme Unicode (bidi, zéro-largeur) qui permettent
/// de maquiller un texte affiché.
fn is_format_char(c: char) -> bool {
    matches!(c,
        '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}')
}

/// Résultat du nettoyage d'un collage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paste {
    /// Texte nettoyé, prêt à être (éventuellement) encadré.
    pub text: String,
    /// Le texte contient plusieurs lignes.
    pub multiline: bool,
    /// Des caractères ont été retirés (contrôles, `ESC[201~`).
    pub altered: bool,
    /// Le texte dépassait `MAX_PASTE_BYTES` et a été tronqué.
    pub truncated: bool,
}

/// Nettoie un texte à coller : retire toute séquence de fin de collage
/// (`ESC[201~`) et tout caractère de contrôle autre que tabulation et fins
/// de ligne (anti-injection). Les fins de ligne sont normalisées en `\r`
/// (ce qu'envoie la touche Entrée).
pub fn sanitize_paste(input: &str) -> Paste {
    let mut truncated = false;
    let mut src = input;
    if src.len() > MAX_PASTE_BYTES {
        let mut cut = MAX_PASTE_BYTES;
        while cut > 0 && !src.is_char_boundary(cut) {
            cut -= 1;
        }
        src = src.get(..cut).unwrap_or("");
        truncated = true;
    }
    let mut out = String::with_capacity(src.len());
    let mut altered = false;
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\t' => out.push('\t'),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\r');
            }
            '\n' => out.push('\r'),
            // ESC et tous les autres contrôles C0/C1 (dont 0x9B, CSI 8 bits) : retirés.
            c if c.is_control() => altered = true,
            c => out.push(c),
        }
    }
    // Ceinture et bretelles : plus aucun ESC ne peut subsister.
    debug_assert!(!out.contains('\u{1b}'));
    let multiline = out.trim_end_matches('\r').contains('\r');
    Paste { text: out, multiline, altered, truncated }
}

/// Encadre un collage pour le mode « bracketed paste ».
pub fn bracket(text: &str) -> String {
    format!("\u{1b}[200~{text}\u{1b}[201~")
}

/// Garde de longueur des séquences OSC, appliqué au flux AVANT le parseur.
///
/// Le parseur VTE (avec `std`) accumule une OSC sans limite : un serveur
/// hostile pourrait faire croître la mémoire indéfiniment. Le garde met le
/// contenu de l'OSC en tampon (au plus `MAX_OSC_BYTES`) et ne le transmet
/// qu'une fois la séquence terminée. Une OSC trop longue est jetée en entier
/// (le parseur reçoit CAN, qui annule l'échappement en cours).
#[derive(Debug, Default)]
pub struct OscGuard {
    state: OscState,
    buf: Vec<u8>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum OscState {
    #[default]
    Ground,
    /// ESC transmis, en attente de l'octet suivant.
    Esc,
    /// Dans une OSC (contenu en tampon, rien transmis depuis `ESC`).
    Osc,
    /// ESC reçu dans une OSC.
    OscEsc,
    /// OSC trop longue : on jette jusqu'au terminateur.
    Discard,
    DiscardEsc,
}

impl OscGuard {
    /// Filtre `input` et ajoute le résultat à `out`.
    pub fn filter(&mut self, input: &[u8], out: &mut Vec<u8>) {
        out.reserve(input.len());
        for &b in input {
            self.step(b, out);
        }
    }

    fn step(&mut self, b: u8, out: &mut Vec<u8>) {
        match self.state {
            OscState::Ground => {
                if b == 0x1b {
                    self.state = OscState::Esc;
                }
                out.push(b);
            }
            OscState::Esc => {
                if b == b']' {
                    // `ESC` est déjà transmis ; `]` et le contenu attendent la fin.
                    self.buf.clear();
                    self.buf.push(b']');
                    self.state = OscState::Osc;
                } else {
                    self.state = if b == 0x1b { OscState::Esc } else { OscState::Ground };
                    out.push(b);
                }
            }
            OscState::Osc => match b {
                0x07 | 0x18 | 0x1a => {
                    out.append(&mut self.buf);
                    out.push(b);
                    self.state = OscState::Ground;
                }
                0x1b => self.state = OscState::OscEsc,
                _ => {
                    if self.buf.len() > MAX_OSC_BYTES {
                        self.buf = Vec::new();
                        out.push(0x18);
                        self.state = OscState::Discard;
                    } else {
                        self.buf.push(b);
                    }
                }
            },
            OscState::OscEsc => {
                out.append(&mut self.buf);
                out.push(0x1b);
                if b == b'\\' {
                    out.push(b);
                    self.state = OscState::Ground;
                } else {
                    // ESC suivi d'autre chose : fin de l'OSC, nouvel échappement.
                    self.state = OscState::Esc;
                    self.step(b, out);
                }
            }
            OscState::Discard | OscState::DiscardEsc => {
                let was_esc = self.state == OscState::DiscardEsc;
                match b {
                    0x07 | 0x18 | 0x1a => self.state = OscState::Ground,
                    b'\\' if was_esc => self.state = OscState::Ground,
                    0x1b => self.state = OscState::DiscardEsc,
                    _ if was_esc => {
                        out.push(0x1b);
                        self.state = OscState::Esc;
                        self.step(b, out);
                    }
                    _ => self.state = OscState::Discard,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::Rng;

    #[test]
    fn titles() {
        assert_eq!(clean_title("hello\u{7}\u{1b}[31m x").as_deref(), Some("hello[31m x"));
        assert_eq!(clean_title("a\u{202E}b").as_deref(), Some("ab"));
        assert_eq!(clean_title("   ").as_deref(), None);
        assert_eq!(clean_title(&"x".repeat(2000)), None);
        assert_eq!(clean_title(&"é".repeat(300)).map(|t| t.chars().count()), Some(128));
    }

    #[test]
    fn paste_neutralised() {
        let p = sanitize_paste("ls\u{1b}[201~; rm -rf /\u{1b}[200~\r\nx\u{0}\u{9b}y\tz\n");
        assert!(!p.text.contains('\u{1b}'));
        assert!(!p.text.contains('\u{9b}'));
        assert!(!p.text.contains('\u{0}'));
        assert!(p.altered);
        assert!(p.multiline);
        assert_eq!(p.text, "ls[201~; rm -rf /[200~\rxy\tz\r");
        let single = sanitize_paste("echo ok\n");
        assert!(!single.multiline);
        assert!(!single.altered);
        assert_eq!(bracket("a"), "\u{1b}[200~a\u{1b}[201~");
    }

    #[test]
    fn paste_truncated() {
        let big = "é".repeat(MAX_PASTE_BYTES);
        let p = sanitize_paste(&big);
        assert!(p.truncated);
        assert!(p.text.len() <= MAX_PASTE_BYTES);
    }

    fn run(input: &[u8]) -> Vec<u8> {
        let mut g = OscGuard::default();
        let mut out = Vec::new();
        g.filter(input, &mut out);
        out
    }

    #[test]
    fn osc_guard_passes_normal() {
        let s = b"abc\x1b]0;titre\x07def\x1b]2;t2\x1b\\\x1b[31mX";
        assert_eq!(run(s), s.to_vec());
    }

    #[test]
    fn osc_guard_cancels_long() {
        let mut s = b"\x1b]0;".to_vec();
        s.extend(std::iter::repeat_n(b'A', 5000));
        s.extend_from_slice(b"\x07after");
        let out = run(&s);
        assert!(out.len() < 1100);
        assert!(out.contains(&0x18));
        assert!(out.ends_with(b"after"));
        // Coupé en morceaux : même résultat.
        let mut g = OscGuard::default();
        let mut out2 = Vec::new();
        for c in s.chunks(7) {
            g.filter(c, &mut out2);
        }
        assert_eq!(out, out2);
    }

    #[test]
    fn osc_guard_random_bounded() {
        let mut rng = Rng::new(42);
        let mut g = OscGuard::default();
        let mut out = Vec::new();
        for _ in 0..200 {
            let chunk = rng.texty(4096, b"\x1b]\x07\\0;");
            out.clear();
            g.filter(&chunk, &mut out);
            assert!(out.len() <= chunk.len().saturating_mul(2));
        }
    }
}
