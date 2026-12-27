//! 7.1.5 : la commande en cours de frappe, sans l'invite du serveur.
//!
//! Le serveur ne dit pas où finit l'invite : à la première frappe qui suit une
//! validation, le texte à gauche du curseur EST l'invite. Son texte est retenu, pas sa
//! position : un défilement, un redimensionnement ou un écran effacé n'y changent rien.
//! Dans le doute, `exact` est faux : on peut sélectionner, jamais effacer.

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::TermMode;

use sshclient_core::limits::MAX_COMMAND_LINE_CELLS;

use super::emu::Emulator;

/// Efface la commande dans un shell : fin de ligne (^E), puis tout ce qui précède (^U).
pub const ERASE_COMMAND: [u8; 2] = [0x05, 0x15];

#[derive(Default)]
pub(super) struct Prompt {
    /// Une frappe a suivi la dernière validation.
    typed: bool,
    text: Vec<char>,
    /// Invite de droite (zsh, fish), qui n'est pas dans la commande.
    right: Vec<char>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CommandLine {
    start: Point,
    end: Point,
    /// Invite reconnue et rien d'affiché plus bas : c'est toute la commande.
    exact: bool,
}

/// Longueur sans les blancs de fin.
fn trimmed(c: &[char]) -> usize {
    c.iter().rposition(|c| !c.is_whitespace()).map_or(0, |i| i.saturating_add(1))
}

impl Emulator {
    /// À appeler AVANT l'envoi d'une saisie au serveur.
    pub fn note_input(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if self.mode().contains(TermMode::ALT_SCREEN) {
            self.prompt.typed = false;
            return;
        }
        if !self.prompt.typed {
            if let Some((cells, cursor)) = self.cursor_line() {
                let chars: Vec<char> = cells.iter().map(|(_, c)| *c).collect();
                let (left, right) = chars.split_at(cursor.min(chars.len()));
                // Rien à gauche : invite pas encore arrivée, la précédente reste valable.
                if trimmed(left) > 0 {
                    self.prompt.text = left.to_vec();
                    let right = right.get(..trimmed(right)).unwrap_or_default();
                    self.prompt.right = right.iter().copied().skip_while(|c| c.is_whitespace()).collect();
                }
            }
            self.prompt.typed = true;
        }
        // Entrée, ^C, ^D, ^Z : une nouvelle invite suivra.
        let submits = |b: &u8| matches!(b, b'\r' | b'\n' | 0x03 | 0x04 | 0x1a);
        // Collage encadré : ses fins de ligne n'exécutent rien.
        if bytes.starts_with(b"\x1b[200~") {
            return;
        }
        match bytes.iter().rposition(submits) {
            Some(i) if i.saturating_add(1) == bytes.len() => self.prompt.typed = false,
            // Plusieurs lignes envoyées d'un coup : la suite est déjà tapée, invite inconnue.
            Some(_) => self.prompt.text.clear(),
            None => {}
        }
    }

    /// Sélectionne la commande en cours de frappe (la ligne entière si l'invite n'est pas
    /// reconnue). `false` : rien de tapé, ou déjà sélectionnée ; rien ne change alors.
    pub fn select_command(&mut self) -> bool {
        let Some(c) = self.command_line().filter(|c| !self.is_selected(c)) else { return false };
        self.scroll_to_bottom();
        let mut sel = Selection::new(SelectionType::Simple, c.start, Side::Left);
        sel.update(c.end, Side::Right);
        self.term.selection = Some(sel);
        self.force_full = true;
        true
    }

    /// La sélection est-elle TOUTE la commande en cours, de façon certaine ?
    #[must_use]
    pub fn whole_command_selected(&self) -> bool {
        !self.mode().contains(TermMode::ALT_SCREEN)
            && self.command_line().is_some_and(|c| c.exact && self.is_selected(&c))
    }

    fn is_selected(&self, c: &CommandLine) -> bool {
        let range = self.term.selection.as_ref().and_then(|s| s.to_range(&self.term));
        range.is_some_and(|r| !r.is_block && r.start == c.start && r.end == c.end)
    }

    fn command_line(&self) -> Option<CommandLine> {
        if !self.prompt.typed {
            return None;
        }
        let (cells, _) = self.cursor_line()?;
        let chars: Vec<char> = cells.iter().map(|(_, c)| *c).collect();
        let (prompt, right) = (&self.prompt.text, &self.prompt.right);
        let known = !prompt.is_empty() && chars.starts_with(prompt);
        let mut len = trimmed(&chars);
        if known && !right.is_empty() {
            if let Some(rest) = chars.get(..len).and_then(|c| c.strip_suffix(right.as_slice())) {
                len = trimmed(rest);
            }
        }
        let first = if known { prompt.len() } else { 0 };
        let typed = cells.get(first..len).filter(|c| !c.is_empty())?;
        let (start, mut end) = (typed.first()?.0, typed.last()?.0);
        let grid = self.term.grid();
        if grid[end].flags.contains(Flags::WIDE_CHAR) && end.column < grid.last_column() {
            end.column += 1;
        }
        let below = cells.last()?.0.line.0.saturating_add(1)..=grid.bottommost_line().0;
        let exact = known && below.map(Line).all(|l| grid[l].is_clear());
        Some(CommandLine { start, end, exact })
    }

    /// Ligne du curseur, repliée sur plusieurs rangées si besoin : caractères et
    /// positions, et rang du curseur. `None` : trop longue.
    fn cursor_line(&self) -> Option<(Vec<(Point, char)>, usize)> {
        let grid = self.term.grid();
        let last = grid.last_column();
        let folded = |l: Line| grid[l][last].flags.contains(Flags::WRAPLINE);
        let at = grid.cursor.point;
        let max_rows = MAX_COMMAND_LINE_CELLS.checked_div(grid.columns()).unwrap_or(0).max(1);
        let (mut top, mut bottom, mut rows) = (at.line, at.line, 1usize);
        while top > grid.topmost_line() && folded(top - 1i32) {
            top -= 1i32;
            rows = rows.saturating_add(1);
            if rows > max_rows {
                return None;
            }
        }
        while bottom < grid.bottommost_line() && folded(bottom) {
            bottom += 1i32;
            rows = rows.saturating_add(1);
            if rows > max_rows {
                return None;
            }
        }
        let mut cells = Vec::new();
        let mut cursor = 0usize;
        for l in (top.0..=bottom.0).map(Line) {
            for c in (0..grid.columns()).map(Column) {
                let p = Point::new(l, c);
                let cell = &grid[p];
                if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                    continue;
                }
                if p < at || (p == at && grid.cursor.input_needs_wrap) {
                    cursor = cursor.saturating_add(1);
                }
                cells.push((p, cell.c));
            }
        }
        Some((cells, cursor))
    }
}

#[cfg(test)]
mod tests {
    use super::super::emu::GridSize;
    use super::*;
    use sshclient_core::testutil::Rng;

    const P: &str = "user@example:~ $ ";

    fn emu(cols: u16) -> Emulator {
        Emulator::with_defaults(GridSize { cols, rows: 10 })
    }

    /// Frappe, puis écho du serveur.
    fn typed(e: &mut Emulator, s: &str) {
        for c in s.chars() {
            e.note_input(c.to_string().as_bytes());
            e.feed(c.to_string().as_bytes());
        }
    }

    /// Ce que Ctrl+A sélectionne, et si Ctrl+X l'effacerait.
    fn selected(e: &mut Emulator) -> (Option<String>, bool) {
        e.clear_selection();
        assert_eq!(e.select_command(), e.selection_text().is_some());
        (e.selection_text(), e.whole_command_selected())
    }

    fn command(s: &str) -> (Option<String>, bool) {
        (Some(s.into()), true)
    }

    #[test]
    fn v715_only_the_typed_command() {
        let mut e = emu(40);
        e.feed(b"Bienvenue\r\n");
        e.feed(P.as_bytes());
        assert_eq!(selected(&mut e), (None, false), "rien de tapé");
        typed(&mut e, "echo é漢");
        assert_eq!(selected(&mut e), command("echo é漢"));
        assert!(!e.select_command(), "déjà sélectionnée : l'appelant prend tout");
        // Curseur au milieu de la commande : toute la commande.
        e.feed(b"\x1b[D\x1b[D\x1b[D\x1b[D");
        assert_eq!(selected(&mut e), command("echo é漢"));
        // Repliée sur trois rangées, puis fenêtre changée, écran effacé, historique.
        typed(&mut e, "\u{5}");
        e.feed(b"\r\n");
        e.note_input(b"\r");
        e.feed(P.as_bytes());
        let long = "x".repeat(70);
        typed(&mut e, &long);
        assert_eq!(selected(&mut e), command(&long));
        for cols in [25, 90, 40] {
            e.resize(GridSize { cols, rows: 10 });
            assert_eq!(selected(&mut e), command(&long), "{cols} colonnes");
        }
        e.feed(format!("\x1b[H\x1b[2J{P}{long}").as_bytes());
        e.scroll_lines(i32::MAX);
        assert_eq!(selected(&mut e), command(&long));
        assert_eq!(e.display_offset(), 0, "commande visible");
        // Commande validée : plus rien de tapé, même avec du texte à l'écran.
        e.note_input(b"\r");
        e.feed(b"\r\nresultat\r\n");
        e.feed(P.as_bytes());
        assert_eq!(selected(&mut e), (None, false));
        // Rappel de l'historique du shell, et collage encadré de plusieurs lignes.
        e.note_input(b"\x1b[A");
        e.feed(b"ls -l");
        assert_eq!(selected(&mut e), command("ls -l"));
        e.note_input(b"\x1b[200~;\ra\x1b[201~");
        e.feed(b";a");
        assert_eq!(selected(&mut e), command("ls -l;a"));
    }

    /// Invite de droite (zsh) : jamais dans la commande.
    #[test]
    fn v715_right_prompt_is_left_out() {
        let mut e = emu(40);
        e.feed(format!("{P}\x1b[1;36H12:30\x1b[1;{}H", P.len() + 1).as_bytes());
        typed(&mut e, "ls");
        assert_eq!(selected(&mut e), command("ls"));
    }

    /// Dans le doute : sélection permise, effacement jamais.
    #[test]
    fn v715_never_erases_when_unsure() {
        // Commande de plusieurs lignes : le curseur est sur la dernière, sans invite.
        let mut e = emu(40);
        e.feed(P.as_bytes());
        typed(&mut e, "for");
        e.feed(b"\r\nsuite");
        assert_eq!(selected(&mut e), (Some("suite".into()), false));
        // Curseur remonté sur la première : du texte reste plus bas.
        e.feed(b"\x1b[A");
        assert_eq!(selected(&mut e), (Some("for".into()), false));
        // Programme sans invite (`cat`).
        let mut e = emu(40);
        typed(&mut e, "abc");
        assert_eq!(selected(&mut e), (Some("abc".into()), false));
        // Plusieurs lignes envoyées d'un coup : invite suivante jamais vue.
        let mut e = emu(40);
        e.feed(P.as_bytes());
        e.note_input(b"a\rb");
        e.feed(format!("a\r\n{P}b").as_bytes());
        typed(&mut e, "c");
        assert_eq!(selected(&mut e), (Some(format!("{P}bc")), false));
        // Une partie, plus que la commande, ou un bloc : copie seule.
        let mut e = emu(40);
        e.feed(P.as_bytes());
        typed(&mut e, "abc");
        let n = P.len();
        for (ty, from, to) in [
            (SelectionType::Simple, n, n + 1),
            (SelectionType::Simple, n + 1, n + 2),
            (SelectionType::Lines, n, n + 2),
            (SelectionType::Block, n, n + 2),
        ] {
            e.start_selection(ty, from, 0, Side::Left);
            e.update_selection(to, 0, Side::Right);
            assert!(!e.whole_command_selected(), "{ty:?} {from}..{to}");
        }
        // Toute la commande, à la souris : comme Ctrl+A.
        e.start_selection(SelectionType::Simple, n, 0, Side::Left);
        e.update_selection(n + 2, 0, Side::Right);
        assert!(e.whole_command_selected());
        // Programme plein écran : jamais.
        e.feed(b"\x1b[?1049h");
        e.note_input(b"x");
        assert_eq!(selected(&mut e), (None, false));
    }

    /// Frappe plus rapide que le serveur : l'invite précédente sert encore.
    #[test]
    fn v715_typing_ahead_of_the_prompt() {
        let mut e = emu(40);
        e.feed(P.as_bytes());
        typed(&mut e, "a");
        e.note_input(b"\r");
        e.feed(b"\r\n");
        e.note_input(b"ls");
        e.feed(format!("{P}ls").as_bytes());
        assert_eq!(selected(&mut e), command("ls"));
    }

    /// Sorties hostiles, tailles extrêmes, ligne sans fin : jamais de panique, bornée.
    #[test]
    fn v715_hostile_output_is_bounded() {
        let mut r = Rng::new(715);
        for (cols, rows) in [(1, 1), (2, 1), (3, 2), (80, 24), (500, 300)] {
            let mut e = Emulator::with_defaults(GridSize::clamped(cols, rows));
            for _ in 0..400 {
                let len = usize::try_from(r.next_u64() % 40).unwrap();
                let bytes: Vec<u8> = (0..len).map(|_| (r.next_u64() & 0xFF) as u8).collect();
                e.feed(&bytes);
                e.feed("漢".as_bytes());
                e.note_input(&bytes);
                let _ = (e.select_command(), e.whole_command_selected());
            }
        }
        let mut e = Emulator::with_defaults(GridSize { cols: 80, rows: 24 });
        e.feed(P.as_bytes());
        typed(&mut e, "x");
        e.feed("x".repeat(MAX_COMMAND_LINE_CELLS + 80).as_bytes());
        assert_eq!(selected(&mut e), (None, false), "trop longue");
        assert!(e.prompt.text.len() <= MAX_COMMAND_LINE_CELLS);
    }
}
