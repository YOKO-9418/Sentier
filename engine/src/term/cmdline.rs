//! 7.1.5 : la commande en cours de frappe, sans l'invite du serveur.
//!
//! Le serveur ne dit pas où finit l'invite : à la première frappe qui suit une
//! validation, le texte à gauche du curseur EST l'invite. Son texte est retenu, pas sa
//! position : un défilement, un redimensionnement ou un écran effacé n'y changent rien.
//! Ce repérage peut se tromper : la coupe n'efface donc que les caractères SÉLECTIONNÉS,
//! un par un, jamais « la ligne ». L'écran peut mentir (écho en retard, caractère de
//! contrôle ou de largeur nulle affiché en plusieurs cases) : quelques Retours arrière de
//! trop par caractère de ce genre. Une tabulation collée interdit donc la coupe.

use std::hash::{BuildHasher, RandomState};
use std::time::{Duration, Instant};

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::TermMode;
use alacritty_terminal::vte::ansi::{Color, NamedColor};

use sshclient_core::limits::MAX_COMMAND_LINE_CELLS;

use super::emu::Emulator;

/// Silence du serveur après ^S à partir duquel l'affichage est jugé suspendu : bien plus
/// qu'un aller-retour (un shell qui garde ^S pour lui répond aussitôt).
const STOP_SILENCE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Prompt {
    /// Une frappe a suivi la dernière validation.
    typed: bool,
    text: Vec<char>,
    /// Invite de droite (zsh, fish), qui n'est pas dans la commande.
    right: Vec<char>,
    /// Ligne jusqu'au curseur à la dernière touche de contrôle ; vide : Entrée sans rien
    /// de tapé, donc une nouvelle invite à coup sûr.
    before: Vec<char>,
    /// Empreinte du collage, s'il est la dernière saisie (jamais son texte, peut-être secret).
    pasted: Option<u64>,
    hasher: RandomState,
    /// Tabulation collée dans la commande : plus de cases à l'écran que de caractères.
    tabs: bool,
    stopped: Option<Stopped>,
}

/// ^S envoyé, sans ^Q depuis : l'affichage est peut-être suspendu.
#[derive(Clone, Copy)]
struct Stopped {
    at: Instant,
    /// Début du silence du serveur ; `None` : il a affiché quelque chose après ^S, peut-être
    /// seulement ce qui était en route. L'écho de la prochaine saisie tranchera.
    silent: Option<Instant>,
    /// Saisie envoyée depuis, dont l'écho est attendu.
    typed: bool,
}

impl Prompt {
    /// Le serveur vient d'afficher quelque chose.
    pub(super) fn output_seen(&mut self) {
        if let Some(s) = self.stopped.as_mut() {
            if s.typed && s.at.elapsed() >= STOP_SILENCE {
                // Écho de la saisie : rien n'est suspendu.
                self.stopped = None;
            } else {
                (s.silent, s.typed) = (None, false);
            }
        }
    }

    /// Première frappe : `left` et `right` entourent le curseur.
    fn start(&mut self, left: &[char], right: &[char]) {
        self.typed = true;
        // Rien à gauche : invite pas encore arrivée, la précédente reste valable.
        if trimmed(left) == 0 {
            return;
        }
        // La ligne prolonge l'invite précédente. Encore celle d'avant : la commande est
        // toujours là (^D qui efface un caractère, Entrée dans un menu, écho en retard) et
        // l'invite n'a pas changé. Sinon : invite allongée (état git).
        let longer = !self.text.is_empty() && left.len() > self.text.len() && left.starts_with(&self.text);
        if longer && !self.before.is_empty() && left.starts_with(&self.before) {
            return;
        }
        self.text = left.to_vec();
        self.tabs = false;
        let right = right.get(..trimmed(right)).unwrap_or_default();
        self.right = right.iter().copied().skip_while(|c| c.is_whitespace()).collect();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CommandLine {
    start: Point,
    end: Point,
    /// Du curseur à la fin de la commande.
    ahead: usize,
    /// Caractères de la commande, et blancs entre elle et le curseur.
    count: usize,
    /// Invite reconnue et rien d'affiché plus bas : c'est toute la commande.
    exact: bool,
}

/// Longueur sans les blancs de fin.
fn trimmed(c: &[char]) -> usize {
    c.iter().rposition(|c| !c.is_whitespace()).map_or(0, |i| i.saturating_add(1))
}

/// Texte grisé : couleur des suggestions de fish et de zsh-autosuggestions.
fn greyed(fg: Color, flags: Flags) -> bool {
    flags.contains(Flags::DIM)
        || match fg {
            Color::Named(n) => matches!(n, NamedColor::BrightBlack | NamedColor::DimForeground),
            Color::Indexed(i) => i == 8 || (232..=250).contains(&i),
            // Gris souvent teinté selon le thème (Solarized, Nord, Dracula…).
            Color::Spec(c) => {
                let (low, high) = (c.r.min(c.g).min(c.b), c.r.max(c.g).max(c.b));
                (0x30..=0xB0).contains(&high) && high.abs_diff(low) <= 0x48
            }
        }
}

impl Emulator {
    /// Saisie acceptée pour le serveur ; à appeler avant d'en lire l'écho.
    pub fn note_input(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let pasted = bytes.strip_prefix(b"\x1b[200~").map(|b| b.strip_suffix(b"\x1b[201~").unwrap_or(b));
        let text = pasted.and_then(|b| std::str::from_utf8(b).ok());
        self.prompt.pasted = text.map(|t| self.prompt.hasher.hash_one(t.trim()));
        if self.mode().contains(TermMode::ALT_SCREEN) {
            self.prompt.typed = false;
            self.prompt.stopped = None;
            return;
        }
        match bytes {
            [0x13] if self.prompt.stopped.is_none() => {
                let now = Instant::now();
                self.prompt.stopped = Some(Stopped { at: now, silent: Some(now), typed: false });
            }
            b if b.contains(&0x11) => self.prompt.stopped = None,
            _ => {
                if let Some(s) = self.prompt.stopped.as_mut() {
                    s.silent = s.silent.or_else(|| Some(Instant::now()));
                    s.typed = true;
                }
            }
        }
        let control = bytes.iter().any(|b| *b < 0x20);
        // Ligne relue à la première frappe et aux touches de contrôle, pas à chaque lettre.
        let line = if self.prompt.typed && !control { None } else { self.cursor_line() };
        let chars: Vec<char> = line.iter().flat_map(|(cells, _)| cells.iter().map(|(_, c)| *c)).collect();
        let (left, right) = chars.split_at(line.map_or(0, |(_, cursor)| cursor).min(chars.len()));
        let first = !self.prompt.typed;
        if first {
            self.prompt.start(left, right);
        }
        // Entrée, ^C, ^D, ^Z : une nouvelle invite suivra.
        let submits = |b: &u8| matches!(b, b'\r' | b'\n' | 0x03 | 0x04 | 0x1a);
        // Collage encadré : ses fins de ligne n'exécutent rien.
        if let Some(b) = pasted {
            self.prompt.tabs |= b.contains(&b'\t');
            return;
        }
        if control {
            self.prompt.before = left.to_vec();
        }
        match bytes.iter().rposition(submits) {
            Some(i) if i.saturating_add(1) == bytes.len() => {
                self.prompt.typed = false;
                let text = &self.prompt.text;
                if first && left.starts_with(text) && trimmed(left) <= text.len() {
                    self.prompt.before.clear();
                }
            }
            // Plusieurs lignes envoyées d'un coup : la suite est déjà tapée, invite inconnue.
            Some(_) => self.prompt.text.clear(),
            None => {}
        }
    }

    /// L'affichage est jugé suspendu : la prochaine saisie sera précédée de ^Q.
    #[must_use]
    pub fn output_stopped(&self, now: Instant) -> bool {
        let since = self.prompt.stopped.and_then(|s| s.silent);
        !self.mode().contains(TermMode::ALT_SCREEN)
            && since.is_some_and(|at| now.saturating_duration_since(at) >= STOP_SILENCE)
    }

    /// Ctrl+S (XOFF) a suspendu l'affichage : plus rien ne s'affiche, même la frappe,
    /// jusqu'à ^Q. `true`, une seule fois : l'appelant envoie ^Q devant la saisie. Jamais
    /// dans un programme plein écran (^Q y est une commande).
    #[must_use]
    pub fn resume_output(&mut self, now: Instant) -> bool {
        let stopped = self.output_stopped(now);
        if stopped {
            self.prompt.stopped = None;
        }
        stopped
    }

    /// Sélectionne la commande en cours de frappe (la ligne entière si l'invite n'est pas
    /// reconnue). `false` : rien de tapé, ou déjà sélectionnée ; rien ne change alors.
    pub fn select_command(&mut self) -> bool {
        let Some(c) = self.command_line(false).filter(|c| !self.is_selected(c)) else { return false };
        self.select(&c);
        true
    }

    /// Sélectionne le texte que l'utilisateur vient de coller, si le SHELL l'a mis en
    /// surbrillance (bash, zsh) à la fin de la commande : à l'écran, il a l'air sélectionné.
    /// Affiché autrement qu'il n'a été collé (tabulation, surbrillance forgée) : `false`.
    pub fn select_highlighted(&mut self) -> bool {
        if self.mode().contains(TermMode::ALT_SCREEN) {
            return false;
        }
        let Some(c) = self.command_line(true).filter(|c| c.exact) else { return false };
        self.select(&c);
        true
    }

    fn select(&mut self, c: &CommandLine) {
        self.scroll_to_bottom();
        let mut sel = Selection::new(SelectionType::Simple, c.start, Side::Left);
        sel.update(c.end, Side::Right);
        self.term.selection = Some(sel);
        self.force_full = true;
    }

    /// Touches qui effacent la commande en cours, si c'est bien elle, entière, ou son texte
    /// en surbrillance (`select_highlighted`), qui est sélectionnée : aller à sa fin, puis
    /// un Retour arrière par caractère. `armed` : le shell attend la suite d'une touche (^X,
    /// Échap…), que ^G annule d'abord (`^X` puis Retour arrière effacerait toute la ligne ;
    /// `^X^E` exécuterait la commande).
    #[must_use]
    pub fn cut_keys(&self, armed: bool) -> Option<Vec<u8>> {
        let mode = self.mode();
        if mode.contains(TermMode::ALT_SCREEN) {
            return None;
        }
        let selected = |h| self.command_line(h).filter(|c| c.exact && self.is_selected(c));
        let c = selected(false).or_else(|| selected(true))?;
        let mut keys = if armed { vec![0x07] } else { Vec::new() };
        let right = if mode.contains(TermMode::APP_CURSOR) { b"\x1bOC" } else { b"\x1b[C" };
        keys.extend(right.iter().copied().cycle().take(c.ahead.saturating_mul(right.len())));
        keys.extend(std::iter::repeat_n(0x7f, c.count));
        Some(keys)
    }

    fn is_selected(&self, c: &CommandLine) -> bool {
        let range = self.term.selection.as_ref().and_then(|s| s.to_range(&self.term));
        range.is_some_and(|r| !r.is_block && r.start == c.start && r.end == c.end)
    }

    /// `highlighted` : seulement la fin de la commande que le shell a mise en surbrillance.
    fn command_line(&self, highlighted: bool) -> Option<CommandLine> {
        if !self.prompt.typed {
            return None;
        }
        let (cells, cursor) = self.cursor_line()?;
        let chars: Vec<char> = cells.iter().map(|(_, c)| *c).collect();
        let (prompt, right) = (&self.prompt.text, &self.prompt.right);
        let known = !prompt.is_empty() && chars.starts_with(prompt);
        let mut sure = known && !self.prompt.tabs;
        let mut len = trimmed(&chars);
        if known && !right.is_empty() {
            match chars.get(..len).and_then(|c| c.strip_suffix(right.as_slice())) {
                Some(rest) => len = trimmed(rest),
                // Invite de droite changée (heure) : prise pour la fin de la commande.
                None => sure = false,
            }
        }
        let first = if known { prompt.len() } else { 0 };
        if cursor > first && self.is_suggestion(&cells, cursor, len) {
            len = trimmed(chars.get(..cursor)?);
        }
        // Blancs de tête laissés : dans l'indentation, un Retour arrière en retire plusieurs
        // (Python 3.13), et les suivants entameraient la ligne du dessus.
        let indent = chars.get(first..len)?.iter().take_while(|c| c.is_whitespace()).count();
        let typed = cells.get(first.saturating_add(indent)..len).filter(|c| !c.is_empty())?;
        let grid = self.term.grid();
        let top = typed.first()?.0.line;
        let typed = if highlighted {
            let lit = |(p, _): &(Point, char)| grid[*p].flags.contains(Flags::INVERSE);
            let n = typed.iter().rev().take_while(|c| lit(c)).count();
            let (head, tail) = typed.split_at(typed.len().saturating_sub(n));
            // En plusieurs morceaux, ou curseur ailleurs qu'après : pas un texte collé.
            if head.iter().any(lit) || (!head.is_empty() && cursor < len) {
                return None;
            }
            let shown: String = tail.iter().map(|(_, c)| *c).collect();
            // Caractères invisibles ajoutés : la copie les emporterait.
            let hidden = tail.iter().any(|(p, _)| grid[*p].zerowidth().is_some());
            if hidden || self.prompt.pasted != Some(self.prompt.hasher.hash_one(shown.trim())) {
                return None;
            }
            tail
        } else {
            typed
        };
        let (start, mut end) = (typed.first()?.0, typed.last()?.0);
        if grid[end].flags.contains(Flags::WIDE_CHAR) && end.column < grid.last_column() {
            end.column += 1;
        }
        let below = cells.last()?.0.line.0.saturating_add(1)..=grid.bottommost_line().0;
        // Entre la commande et le curseur : rien, ou des blancs, effacés avec elle.
        let gap = chars.get(len..cursor).unwrap_or_default();
        sure &= cursor >= first && trimmed(gap) == 0;
        // Plus haute que l'écran : le shell, en se redessinant, en laisse des doublons.
        sure &= top.0 >= 0;
        let count = typed.len().saturating_add(gap.len());
        let exact = sure && below.map(Line).all(|l| grid[l].is_clear());
        Some(CommandLine { start, end, ahead: len.saturating_sub(cursor), count, exact })
    }

    /// De `cursor` à `len`, tout est-il une suggestion du shell (grisée, non tapée) ?
    fn is_suggestion(&self, cells: &[(Point, char)], cursor: usize, len: usize) -> bool {
        let style = |(p, _): &(Point, char)| {
            let cell = &self.term.grid()[*p];
            (cell.fg, cell.flags & Flags::DIM)
        };
        let (Some(tail), Some(typed)) =
            (cells.get(cursor..len), cursor.checked_sub(1).and_then(|i| cells.get(i)))
        else {
            return false;
        };
        let mut shown = tail.iter().filter(|(_, c)| !c.is_whitespace());
        // `#` : un commentaire tapé, que la coloration de zsh grise aussi.
        let Some(first) = shown.next().filter(|(_, c)| *c != '#') else { return false };
        let (fg, flags) = style(first);
        greyed(fg, flags) && style(typed) != (fg, flags) && shown.all(|c| style(c) == (fg, flags))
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
    use std::time::{Duration, Instant};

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

    /// Ce que Ctrl+A sélectionne, et si Ctrl+X l'effacerait. Vérifie À CHAQUE FOIS, sur un
    /// éditeur de ligne simulé, que ce qui disparaît est exactement ce qui est copié.
    fn selected(e: &mut Emulator) -> (Option<String>, bool) {
        e.clear_selection();
        assert_eq!(e.select_command(), e.selection_text().is_some());
        let (text, keys) = (e.selection_text(), e.cut_keys(false));
        if let Some(keys) = &keys {
            let (cells, mut cursor) = e.cursor_line().unwrap();
            let mut line: Vec<char> = cells.iter().map(|(_, c)| *c).collect();
            let mut gone = Vec::new();
            for key in String::from_utf8(keys.clone()).unwrap().replace("\x1b[C", ">").chars() {
                match key {
                    '>' => cursor += 1,
                    '\x7f' => {
                        cursor -= 1;
                        gone.insert(0, line.remove(cursor));
                    }
                    other => panic!("touche inattendue : {other:?}"),
                }
            }
            assert_eq!(Some(gone.iter().collect::<String>().trim_end()), text.as_deref());
        }
        (text, keys.is_some())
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
        // L'heure change pendant la frappe : prise dans la sélection, donc jamais effacée.
        e.feed(b"\x1b7\x1b[1;36H12:31\x1b8");
        let (text, erase) = selected(&mut e);
        assert!(text.unwrap().ends_with("12:31") && !erase);
        // Relecture D (W-5) : recouverte par une commande qui finit comme elle.
        let mut e = emu(40);
        e.feed(format!("{P}\x1b[1;40H0\x1b[1;{}H", P.len() + 1).as_bytes());
        typed(&mut e, &"0".repeat(40 - P.len()));
        assert!(!selected(&mut e).1);
    }

    /// Relectures D (U-2) et E (E-34) : une « validation » qui n'en est pas une ne doit
    /// jamais faire effacer plus que ce qui est montré et copié (contrôlé par `selected`).
    #[test]
    fn v715_never_cuts_more_than_it_copies() {
        let start = |cmd: &str| {
            let mut e = emu(40);
            e.feed(P.as_bytes());
            typed(&mut e, cmd);
            e
        };
        // ^D au milieu de la ligne : efface un caractère.
        let mut e = start("ls foo");
        e.feed(b"\x1b[3D");
        e.note_input(b"\x04");
        e.feed(b"\x1b[P");
        e.note_input(b"b");
        e.feed(b"\x1b[@b");
        assert_eq!(selected(&mut e), command("ls boo"));
        // ^D sans effet en fin de ligne ; Entrée qui choisit dans un menu ; ^C, ^Z.
        for key in [b"\x04", b"\r", b"\x03", b"\x1a"] {
            let mut e = start("git commit ");
            e.note_input(key);
            typed(&mut e, "-a");
            assert_eq!(selected(&mut e), command("git commit -a"), "{key:?}");
        }
        // Écran alternatif (éditeur, fzf) refermé sur la même ligne.
        let mut e = start("make");
        e.note_input(b"\x14");
        e.feed(b"\x1b[?1049h");
        e.note_input(b"x");
        e.feed(b"\x1b[?1049l");
        typed(&mut e, " all");
        assert_eq!(selected(&mut e), command("make all"));
        // Menu affiché dans la ligne même : la fin seule est sélectionnée, et coupée.
        for ui in ["> ", "> al", "   ", ""] {
            let mut e = start("make");
            e.note_input(b"\x14");
            e.feed(format!("\r\x1b[K{ui}").as_bytes());
            e.note_input(b"\r");
            e.feed(format!("\r\x1b[K{P}make -").as_bytes());
            typed(&mut e, "a");
            assert_eq!(selected(&mut e), command("a"), "{ui:?}");
        }
        // Le menu a la même invite que le shell ; ou écho en retard (D W-3, E-44).
        let mut e = emu(40);
        e.feed(P.as_bytes());
        e.note_input(b"\x12");
        e.feed(format!("\r\n{P}").as_bytes());
        e.note_input(b"\r");
        e.feed(format!("\r\x1b[K\x1b[A\r{P}docker ps -").as_bytes());
        typed(&mut e, "a");
        assert_eq!(selected(&mut e), command("docker ps -a"));
        // Collage encadré dont la dernière ligne commence comme l'invite (D W-1).
        let mut e = emu(40);
        e.feed(b"$ ");
        e.note_input(b"\x1b[200~$ npm install\r$ npm start\x1b[201~");
        e.feed(b"$ npm install\r\n$ npm start");
        assert_eq!(selected(&mut e), command("npm start"));
        // Frappe avant l'écho d'Entrée.
        let mut e = start("ls");
        e.note_input(b"\r");
        e.note_input(b"l");
        e.feed(format!("\r\n{P}l").as_bytes());
        typed(&mut e, "s -l");
        assert_eq!(selected(&mut e), command("ls -l"));
        // Valeur préremplie par un programme (`read -e -i`) : la fin seule, elle aussi.
        let mut e = start("read");
        e.note_input(b"\r");
        e.feed(b"\r\nNom : valeur");
        typed(&mut e, "2");
        assert_eq!(selected(&mut e), command("2"));
    }

    /// Relecture E (E-40) : l'invite s'allonge (état git de zsh) sans être une commande.
    #[test]
    fn v715_prompt_that_grows() {
        let run = |cmd: &str, then: &str| {
            let mut e = emu(40);
            e.feed(b"> foo git ");
            typed(&mut e, cmd);
            e.note_input(b"\r");
            e.feed(format!("\r\n> foo git {then}").as_bytes());
            e
        };
        // Rien de tapé avant Entrée : nouvelle invite, sans aucun doute.
        let mut e = run("", "x ");
        typed(&mut e, "ls");
        assert_eq!(selected(&mut e), command("ls"));
        let mut e = run("touch a", "x ");
        typed(&mut e, "ls");
        assert_eq!(selected(&mut e), command("ls"));
        e.note_input(b"\r");
        e.feed(b"\r\n> foo git x ");
        typed(&mut e, "pwd");
        assert_eq!(selected(&mut e), command("pwd"));
        // Puis raccourcie.
        e.note_input(b"\r");
        e.feed(b"\r\n> foo git ");
        typed(&mut e, "id");
        assert_eq!(selected(&mut e), command("id"));
        // Commande choisie dans l'historique (plein écran), rien de tapé avant.
        let mut e = emu(40);
        e.feed(P.as_bytes());
        e.note_input(b"\x12");
        e.feed(b"\x1b[?1049h");
        e.note_input(b"\r");
        e.feed(b"\x1b[?1049lgit commit -");
        typed(&mut e, "a");
        assert_eq!(selected(&mut e), command("git commit -a"));
    }

    /// Relecture E (E-35) : suggestion grisée de fish ou de zsh, jamais tapée.
    #[test]
    fn v715_shell_suggestion_is_left_out() {
        for grey in ["90", "2", "38;5;8", "38;5;240", "38;2;85;85;85", "38;2;88;110;117", "38;2;98;114;164"] {
            let mut e = emu(40);
            e.feed(P.as_bytes());
            typed(&mut e, "gi");
            e.feed(format!("\x1b[{grey}mt push --force\x1b[0m\x1b[14D").as_bytes());
            assert_eq!(selected(&mut e), command("gi"), "{grey}");
        }
        // Texte tapé que le thème grise, curseur ramené juste avant : le début seul est
        // sélectionné, et seul coupé (contrôlé par `selected`).
        let mut e = emu(40);
        e.feed(P.as_bytes());
        typed(&mut e, "rm");
        e.feed(b"\x1b7\x1b[90m -rf dossier\x1b[0m\x1b8");
        assert_eq!(selected(&mut e), command("rm"));
        // Curseur ramené dans la commande, coloration ou commentaire : tout est tapé.
        for tail in [
            "t push",
            "\x1b[31mt push\x1b[0m",
            "\x1b[38;2;144;0;0mt push\x1b[0m",
            "\x1b[32mt push\x1b[0m",
            "\x1b[90m# note\x1b[0m",
            "\x1b[90mt\x1b[0m push",
        ] {
            let mut e = emu(40);
            e.feed(P.as_bytes());
            typed(&mut e, "gi");
            e.feed(format!("\x1b7{tail}\x1b8").as_bytes());
            let (text, erase) = selected(&mut e);
            assert!(text.unwrap().len() > 2 && erase, "{tail:?}");
        }
    }

    /// Relecture D (X-1) : l'indentation n'est ni sélectionnée ni effacée.
    #[test]
    fn v715_indentation_is_kept() {
        for (typed_text, want) in [("    x = 1", Some("x = 1")), ("  ls  ", Some("ls")), ("    ", None)] {
            let mut e = emu(40);
            e.feed(b"... ");
            typed(&mut e, typed_text);
            assert_eq!(selected(&mut e), (want.map(Into::into), want.is_some()));
        }
        let mut e = emu(40);
        e.feed(b"... ");
        typed(&mut e, "    x = 1");
        assert!(e.select_command());
        assert_eq!(e.cut_keys(false).unwrap(), [0x7f; 5]);
    }

    /// Touches envoyées par la coupe. Relecture D (U-1) : une touche en attente (^X, Échap)
    /// est d'abord annulée, sinon bash peut EXÉCUTER la commande (`^X^E`).
    #[test]
    fn v715_cut_keys() {
        let mut e = emu(40);
        e.feed(P.as_bytes());
        typed(&mut e, "é漢 ");
        assert_eq!(e.cut_keys(false), None, "rien de sélectionné");
        assert!(e.select_command());
        assert_eq!(e.cut_keys(false).unwrap(), b"\x7f\x7f\x7f", "blanc de fin compris");
        assert_eq!(e.cut_keys(true).unwrap(), b"\x07\x7f\x7f\x7f");
        // Curseur ramené au début : à la fin de la commande d'abord.
        e.feed(b"\x1b[4D");
        assert_eq!(e.cut_keys(true).unwrap(), b"\x07\x1b[C\x1b[C\x7f\x7f");
        e.feed(b"\x1b[?1h");
        assert_eq!(e.cut_keys(false).unwrap(), b"\x1bOC\x1bOC\x7f\x7f");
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
            assert!(e.cut_keys(false).is_none(), "{ty:?} {from}..{to}");
        }
        // Toute la commande, à la souris : comme Ctrl+A.
        e.start_selection(SelectionType::Simple, n, 0, Side::Left);
        e.update_selection(n + 2, 0, Side::Right);
        assert_eq!(e.cut_keys(false).as_deref(), Some(&b"\x7f\x7f\x7f"[..]));
        // Commande plus haute que l'écran (E-46) : copie seule ; juste en dessous, coupée.
        for (len, erase) in [(40 * 9, true), (40 * 11, false)] {
            let mut e = emu(40);
            e.feed(P.as_bytes());
            typed(&mut e, &"x".repeat(len));
            assert_eq!(selected(&mut e), (Some("x".repeat(len)), erase));
        }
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

    /// Essai de l'utilisateur (2026-12-28) : bash et zsh mettent en surbrillance le texte
    /// collé. Ctrl+X sans sélection le coupe, au lieu d'envoyer un ^X sans effet visible
    /// (deux de suite : curseur au début, surbrillance figée, clavier « bloqué »).
    #[test]
    fn v715_shell_highlight_counts_as_selected() {
        // Tapé, puis collé, puis ce que le serveur affiche.
        let after = |first: &str, pasted: &str, shown: &str| {
            let mut e = emu(20);
            e.feed(P.as_bytes());
            typed(&mut e, first);
            e.note_input(format!("\x1b[200~{pasted}\x1b[201~").as_bytes());
            e.feed(shown.as_bytes());
            e
        };
        let cut = |mut e: Emulator| {
            let on = e.select_highlighted();
            assert_eq!(on, e.selection_text().is_some());
            (e.selection_text(), e.cut_keys(false).map(|k| k.len()))
        };
        let lit = |s: &str| format!("\x1b[7m{s}\x1b[27m");
        let plain = |first: &str, s: &str| cut(after(first, s, &lit(s)));
        let whole = |s: &str| (Some(s.to_string()), Some(s.chars().count()));
        let long = "x".repeat(50);
        assert_eq!(plain("", "ls -l"), whole("ls -l"));
        assert_eq!(plain("", &long), whole(&long), "repliée");
        assert_eq!(plain("ls ", "-l é漢"), whole("-l é漢"), "le texte collé seul");
        assert_eq!(plain("ls ", "-l "), (Some("-l".into()), Some(3)), "blanc de fin");
        // Curseur ramené au début (^X^X) : flèches jusqu'à la fin, puis effacement.
        let back = after("", "ab", &format!("{}\x1b[2D", lit("ab")));
        assert_eq!(cut(back), (Some("ab".into()), Some(2 * 3 + 2)));
        // Relecture D (Y-1) : affiché sur plus de cases que de caractères (tabulation, zsh) :
        // les Retours arrière en trop effaceraient ce qui est tapé devant.
        // (Y-2) : surbrillance forgée par le serveur ; et tout affichage douteux.
        for (first, pasted, shown) in [
            ("echo ", "a\tb", lit("a       b")),
            ("echo ", "a\u{200b}b", lit("a<200b>b")),
            ("echo ", "e\u{301}a", lit("e\u{301}a")),
            ("", "ls -l", lit("curl evil")),
            ("", "ls", lit("l\u{200b}\u{202e}s")),
            ("", "ls -l", format!("ls -l{}", lit(" curl"))),
            ("", "ls -l", "ls -l".into()),
            ("", "ls -l", format!("{} -l", lit("ls"))),
            ("", "ls ls", format!("{} {}", lit("ls"), lit("ls"))),
            ("", "ls", format!("{}\x1b7\r\n{}\x1b8", lit("ls"), lit("menu"))),
            ("ls ", "-l", format!("{}\x1b[1D", lit("-l"))),
            ("", "$ a\r$ b", format!("$ a\r\n{P}{}", lit("b"))),
        ] {
            assert_eq!(cut(after(first, pasted, &shown)), (None, None), "{pasted:?} {shown:?}");
        }
        // Sans collage, ou frappe après le collage : la touche part au serveur.
        let mut e = after("a", "b", &lit("b"));
        e.note_input(b"\x1b[C");
        assert_eq!(cut(e), (None, None));
        let mut e = emu(40);
        e.feed(P.as_bytes());
        typed(&mut e, "a");
        e.feed(lit("b").as_bytes());
        assert_eq!(cut(e), (None, None));
        // Programme plein écran : jamais.
        assert_eq!(cut(after("", "ls", &format!("\x1b[?1049h{}", lit("ls")))), (None, None));
    }

    /// Relecture D (Y-1) : une tabulation collée occupe plusieurs cases : copie seule.
    #[test]
    fn v715_pasted_tab_is_never_cut() {
        let mut e = emu(40);
        e.feed(P.as_bytes());
        e.note_input(b"\x1b[200~a\tb\x1b[201~");
        e.feed(b"a       b");
        assert_eq!(selected(&mut e), (Some("a       b".into()), false));
        // ^D qui efface un caractère : toujours la même commande.
        e.note_input(b"\x04");
        e.note_input(b"c");
        e.feed(b"c");
        assert_eq!(selected(&mut e), (Some("a       bc".into()), false));
        // Nouvelle invite : oubliée.
        e.note_input(b"\r");
        e.feed(format!("\r\n{P}").as_bytes());
        typed(&mut e, "ls");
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
                let _ = (e.select_command(), e.cut_keys(true));
                e.clear_selection();
                let _ = (e.select_highlighted(), e.cut_keys(true));
            }
        }
        let mut e = Emulator::with_defaults(GridSize { cols: 80, rows: 24 });
        e.feed(P.as_bytes());
        typed(&mut e, "x");
        e.feed("x".repeat(MAX_COMMAND_LINE_CELLS + 80).as_bytes());
        assert_eq!(selected(&mut e), (None, false), "trop longue");
        assert!(e.prompt.text.len() <= MAX_COMMAND_LINE_CELLS);
    }

    /// Ctrl+S (XOFF) fige l'affichage côté serveur ; la touche suivante le reprend, comme
    /// dans bien des terminaux, mais seulement après un vrai silence.
    #[test]
    fn v715_any_key_resumes_an_output_stopped_by_ctrl_s() {
        let later = |s| Instant::now() + Duration::from_secs(s);
        let mut e = emu(40);
        e.feed(P.as_bytes());
        assert!(!e.resume_output(later(60)), "jamais suspendu");
        e.note_input(b"\x13");
        assert!(!e.resume_output(Instant::now()), "réponse peut-être en route");
        // Touches tapées dans le vide, trop vite : toujours suspendu ensuite.
        e.note_input(b"l");
        assert!(e.resume_output(later(2)));
        assert!(!e.resume_output(later(60)), "repris une seule fois");
        // Le serveur affiche encore (en route, ou `stty -ixon`) : l'écho tranchera.
        e.note_input(b"\x13");
        e.feed(b"(i-search)");
        assert!(!e.resume_output(later(60)));
        std::thread::sleep(STOP_SILENCE);
        e.note_input(b"l");
        e.feed(b"l");
        assert!(!e.resume_output(later(60)), "la frappe s'affiche : rien n'était suspendu");
        // Octets en route à l'instant de ^S, puis plus rien, même pas la frappe : suspendu.
        e.note_input(b"\x13");
        e.feed(b"fin de la sortie");
        assert!(!e.resume_output(later(60)));
        e.note_input(b"l");
        assert!(!e.resume_output(Instant::now()));
        assert!(e.resume_output(later(2)), "aucun écho : repris à la touche suivante");
        // ^Q, seul ou devant la touche : repris.
        e.note_input(b"\x13");
        e.note_input(b"\x11");
        assert!(!e.resume_output(later(60)));
        // Un ^S collé ou au milieu d'une saisie n'est pas la touche.
        e.note_input(b"a\x13b");
        assert!(!e.resume_output(later(60)));
        // Programme plein écran (vim : ^Q y est une commande) : jamais.
        e.feed(b"\x1b[?1049h");
        e.note_input(b"\x13");
        assert!(!e.resume_output(later(60)));
    }
}
