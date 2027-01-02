//! Émulation : `alacritty_terminal::Term` + parseur VTE nourris par les
//! octets du canal SSH (aucun PTY local).
//!
//! L'analyse se fait dans la tâche réseau (`Emulator::feed`), le rendu dans le
//! thread UI : les deux partagent l'émulateur via `Arc<Mutex<Emulator>>`.
//! Ordre des verrous : `Emulator` (Term) PUIS `Pending` (événements). Aucun
//! verrou n'est tenu à travers un `.await`.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionRange, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Osc52, Term, TermMode};
use alacritty_terminal::vte::ansi::{CursorShape, Processor, Rgb, StdSyncHandler};

use sshclient_core::limits::{DEFAULT_SCROLLBACK, MAX_COLS, MAX_ROWS, MAX_SCROLLBACK, MIN_COLS, MIN_ROWS};
use sshclient_core::sanitize::{clean_title, OscGuard};

use super::palette::Palette;

/// Réponses du terminal en attente d'envoi : bornées (un distant qui
/// demande des réponses en boucle sans lire ne fait pas grossir la mémoire).
pub(super) const MAX_PENDING_REPLY: usize = 64 * 1024;

/// Taille de grille (colonnes × lignes visibles).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridSize {
    pub cols: u16,
    pub rows: u16,
}

impl GridSize {
    pub fn clamped(cols: u32, rows: u32) -> Self {
        let c = u16::try_from(cols).unwrap_or(MAX_COLS).clamp(MIN_COLS, MAX_COLS);
        let r = u16::try_from(rows).unwrap_or(MAX_ROWS).clamp(MIN_ROWS, MAX_ROWS);
        Self { cols: c, rows: r }
    }
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        usize::from(self.rows)
    }
    fn screen_lines(&self) -> usize {
        usize::from(self.rows)
    }
    fn columns(&self) -> usize {
        usize::from(self.cols)
    }
}

/// Événements produits par le terminal pendant l'analyse.
#[derive(Default)]
pub struct Pending {
    /// Octets à renvoyer au distant (DSR, DA, couleurs…).
    pub reply: Vec<u8>,
    /// Nouveau titre (Some(None) = titre réinitialisé).
    pub title: Option<Option<String>>,
    pub bell: bool,
    /// Taille de cellule (pixels) pour répondre aux requêtes de taille.
    cell_px: (u32, u32),
    palette: Option<Palette>,
}

impl Pending {
    fn push_reply(&mut self, s: &str) {
        if self.reply.len().saturating_add(s.len()) <= MAX_PENDING_REPLY {
            self.reply.extend_from_slice(s.as_bytes());
        }
    }
}

/// Récepteur d'événements branché sur `Term`.
#[derive(Clone)]
pub struct Listener(Arc<Mutex<Pending>>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let mut p = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match event {
            Event::PtyWrite(s) => p.push_reply(&s),
            Event::Title(t) => p.title = Some(clean_title(&t)),
            Event::ResetTitle => p.title = Some(None),
            Event::Bell => p.bell = true,
            Event::ColorRequest(idx, fmt) => {
                if let Some(pal) = &p.palette {
                    let c = match idx {
                        0..=255 => pal.indexed(u8::try_from(idx).unwrap_or(0)),
                        257 => pal.bg,
                        258 => pal.cursor,
                        _ => pal.fg,
                    };
                    let s = fmt(c);
                    p.push_reply(&s);
                }
            }
            Event::TextAreaSizeRequest(fmt) => {
                // La taille réelle est connue de l'émulateur ; réponse minimale sûre.
                let (cw, ch) = p.cell_px;
                let ws = WindowSize {
                    num_lines: 0,
                    num_cols: 0,
                    cell_width: u16::try_from(cw).unwrap_or(0),
                    cell_height: u16::try_from(ch).unwrap_or(0),
                };
                let s = fmt(ws);
                p.push_reply(&s);
            }
            // OSC 52 (presse-papiers distant) : IGNORÉ dans les deux sens.
            Event::ClipboardStore(..) | Event::ClipboardLoad(..) => {}
            _ => {}
        }
    }
}

pub struct Emulator {
    pub term: Term<Listener>,
    parser: Processor<StdSyncHandler>,
    guard: OscGuard,
    scratch: Vec<u8>,
    pending: Arc<Mutex<Pending>>,
    size: GridSize,
    /// Le contenu a changé depuis le dernier rendu (sélection, défilement…).
    pub force_full: bool,
    /// 7.1.5 : invite de la commande en cours de frappe (`cmdline`).
    pub(super) prompt: super::cmdline::Prompt,
}

pub fn term_config(scrollback: usize) -> Config {
    Config {
        scrolling_history: scrollback.min(MAX_SCROLLBACK),
        osc52: Osc52::Disabled,
        kitty_keyboard: false,
        ..Config::default()
    }
}

impl Emulator {
    pub fn new(size: GridSize, scrollback: usize, palette: Palette) -> Self {
        let pending = Arc::new(Mutex::new(Pending { palette: Some(palette), ..Pending::default() }));
        let term = Term::new(term_config(scrollback), &size, Listener(Arc::clone(&pending)));
        Self {
            term,
            parser: Processor::new(),
            guard: OscGuard::default(),
            scratch: Vec::new(),
            pending,
            size,
            force_full: true,
            prompt: super::cmdline::Prompt::default(),
        }
    }

    pub fn with_defaults(size: GridSize) -> Self {
        Self::new(size, DEFAULT_SCROLLBACK, Palette::dark())
    }

    /// Analyse des octets reçus du distant.
    pub fn feed(&mut self, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.prompt.output_seen();
        }
        let mut buf = std::mem::take(&mut self.scratch);
        buf.clear();
        self.guard.filter(bytes, &mut buf);
        self.parser.advance(&mut self.term, &buf);
        // Ne garde pas un gros tampon après un pic de débit.
        if buf.capacity() > 256 * 1024 {
            buf = Vec::new();
        }
        self.scratch = buf;
    }

    /// Échéance d'une mise à jour synchronisée (DEC 2026) en cours.
    pub fn sync_deadline(&self) -> Option<Instant> {
        self.parser.sync_timeout().sync_timeout()
    }

    /// Termine une mise à jour synchronisée dont le délai a expiré.
    pub fn flush_sync(&mut self) {
        if self.sync_deadline().is_some() {
            self.parser.stop_sync(&mut self.term);
        }
    }

    /// Récupère (et vide) les événements en attente.
    pub fn take_pending(&self) -> (Vec<u8>, Option<Option<String>>, bool) {
        let mut p = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        let reply = std::mem::take(&mut p.reply);
        let title = p.title.take();
        let bell = std::mem::replace(&mut p.bell, false);
        (reply, title, bell)
    }

    pub fn size(&self) -> GridSize {
        self.size
    }

    /// Redimensionne la grille ; renvoie `true` si la taille a changé.
    pub fn resize(&mut self, size: GridSize) -> bool {
        if size == self.size {
            return false;
        }
        self.size = size;
        self.term.resize(size);
        self.force_full = true;
        true
    }

    pub fn set_cell_px(&self, w: u32, h: u32) {
        let mut p = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        p.cell_px = (w, h);
    }

    pub fn set_palette(&mut self, palette: Palette) {
        let mut p = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        p.palette = Some(palette);
        drop(p);
        self.force_full = true;
    }

    pub fn mode(&self) -> TermMode {
        *self.term.mode()
    }

    /// Point de la grille correspondant à une cellule visible (colonne et
    /// ligne de la fenêtre, bornées à la grille).
    pub fn viewport_point(&self, col: usize, vline: usize) -> Point {
        let cols = usize::from(self.size.cols).saturating_sub(1);
        let rows = usize::from(self.size.rows).saturating_sub(1);
        let off = i32::try_from(self.term.grid().display_offset()).unwrap_or(0);
        let l = i32::try_from(vline.min(rows)).unwrap_or(0);
        Point::new(Line(l - off), Column(col.min(cols)))
    }

    /// Début de sélection (simple, mot ou ligne selon `ty`).
    pub fn start_selection(&mut self, ty: SelectionType, col: usize, vline: usize, side: Side) {
        let p = self.viewport_point(col, vline);
        self.term.selection = Some(Selection::new(ty, p, side));
        self.force_full = true;
    }

    pub fn update_selection(&mut self, col: usize, vline: usize, side: Side) {
        let p = self.viewport_point(col, vline);
        if let Some(sel) = self.term.selection.as_mut() {
            sel.update(p, side);
            self.force_full = true;
        }
    }

    pub fn clear_selection(&mut self) {
        if self.term.selection.take().is_some() {
            self.force_full = true;
        }
    }

    /// 7.1.5 : sélectionne tout le texte de l'onglet, historique compris, jusqu'à
    /// la dernière ligne non vide (les lignes vides du bas ne sont pas copiées).
    /// L'affichage ne défile pas. Onglet vide : aucune sélection.
    pub fn select_all(&mut self) {
        self.clear_selection();
        let grid = self.term.grid();
        let (top, bottom, last) = (grid.topmost_line(), grid.bottommost_line(), grid.last_column());
        let end = (top.0..=bottom.0).rev().map(Line).find(|l| !grid[*l].is_clear());
        let Some(end) = end else { return };
        let mut sel = Selection::new(SelectionType::Simple, Point::new(top, Column(0)), Side::Left);
        sel.update(Point::new(end, last), Side::Right);
        self.term.selection = Some(sel);
        self.force_full = true;
    }

    /// Texte sélectionné (vide → `None`).
    pub fn selection_text(&mut self) -> Option<String> {
        let r = self.selection_range()?;
        self.mend_first_column(&r);
        // Case laissée vide en bout de ligne par un caractère large passé à la suivante :
        // sélection finissant là, alacritty copie à tort un caractère de la ligne du
        // dessus. Présentée, le temps de la copie, comme une case à ignorer.
        let last = Point::new(r.end.line, self.term.grid().last_column());
        let blank = self.term.grid()[last].flags.contains(Flags::LEADING_WIDE_CHAR_SPACER);
        if blank && r.start == last {
            return None;
        }
        let swap = |term: &mut Term<Listener>| {
            term.grid_mut()[last].flags.toggle(Flags::LEADING_WIDE_CHAR_SPACER | Flags::WIDE_CHAR_SPACER);
        };
        if blank {
            swap(&mut self.term);
        }
        let text = self.term.selection_to_string();
        if blank {
            swap(&mut self.term);
        }
        text.filter(|s| !s.is_empty())
    }

    /// Un effacement du distant peut laisser en première colonne la seconde moitié d'un
    /// caractère large dont la première n'existe plus. alacritty la cherche quand même
    /// une colonne plus à gauche, et déborde (panique) : cases redevenues ordinaires.
    fn mend_first_column(&mut self, r: &SelectionRange) {
        let grid = self.term.grid_mut();
        let (top, bottom) = (grid.topmost_line().max(r.start.line), grid.bottommost_line().min(r.end.line));
        for l in top.0..=bottom.0 {
            let row = &mut grid[Line(l)];
            // Lecture d'abord : l'accès en écriture marque la ligne comme occupée.
            if row[Column(0)].flags.contains(Flags::WIDE_CHAR_SPACER) {
                row[Column(0)].flags.remove(Flags::WIDE_CHAR_SPACER);
            }
        }
    }

    /// Forme et case du curseur (première moitié d'un caractère large), sans passer par
    /// `Term::renderable_content`, qui déborde (panique) dans le cas ci-dessus.
    pub fn cursor(&self) -> (CursorShape, Point) {
        let grid = self.term.grid();
        let mut point = grid.cursor.point;
        if grid[point].flags.contains(Flags::WIDE_CHAR_SPACER) {
            point.column = Column(point.column.0.saturating_sub(1));
        }
        let hidden = !self.mode().contains(TermMode::SHOW_CURSOR);
        (if hidden { CursorShape::Hidden } else { self.term.cursor_style().shape }, point)
    }

    /// Sélection en cours, en points de la grille.
    pub fn selection_range(&self) -> Option<SelectionRange> {
        self.term.selection.as_ref().and_then(|s| s.to_range(&self.term))
    }

    /// Défilement de l'historique (positif = vers le haut).
    pub fn scroll_lines(&mut self, delta: i32) {
        // Borné : alacritty déborde (panique) sur un delta extrême.
        let limit =
            i32::try_from(self.term.grid().history_size().saturating_add(usize::from(self.size.rows)))
                .unwrap_or(i32::MAX / 2);
        let delta = delta.clamp(-limit, limit);
        if delta != 0 {
            self.term.scroll_display(Scroll::Delta(delta));
            self.force_full = true;
        }
    }

    /// Revient en bas (à la saisie).
    pub fn scroll_to_bottom(&mut self) {
        if self.term.grid().display_offset() != 0 {
            self.term.scroll_display(Scroll::Bottom);
            self.force_full = true;
        }
    }

    pub fn display_offset(&self) -> usize {
        self.term.grid().display_offset()
    }

    /// Couleur indexée effective (pour les tests).
    pub fn color_override(&self, i: usize) -> Option<Rgb> {
        self.term.colors()[i]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use alacritty_terminal::vte::ansi::{Color, NamedColor};
    use sshclient_core::testutil::Rng;

    fn emu() -> Emulator {
        Emulator::with_defaults(GridSize { cols: 80, rows: 24 })
    }

    /// 7.1.5 : tout l'onglet, historique compris, quelle que soit la position
    /// affichée ; lignes longues recollées, caractères larges gardés, pas de lignes
    /// vides en trop ; remplacée par la sélection suivante, retirée comme les autres.
    #[test]
    fn v715_select_all_includes_history() {
        let mut e = emu();
        e.select_all();
        assert_eq!(e.selection_text(), None, "onglet vide");
        let mut want = Vec::new();
        for i in 0..100 {
            let l = if i == 50 { "x".repeat(200) } else { format!("ligne {i} 漢") };
            e.feed(l.as_bytes());
            e.feed(b"\r\n");
            want.push(l);
        }
        for up in [0, 30, i32::MAX] {
            e.scroll_lines(up);
            let shown = e.display_offset();
            e.select_all();
            assert_eq!(e.selection_text().unwrap(), want.join("\n"), "{up}");
            assert_eq!(e.display_offset(), shown, "l'affichage ne bouge pas");
        }
        e.clear_selection();
        assert_eq!(e.selection_text(), None);
        // Historique plein et tailles extrêmes : jamais de panique.
        for (cols, rows) in [(1, 1), (2, 1), (500, 300)] {
            let mut e = Emulator::with_defaults(GridSize::clamped(cols, rows));
            for _ in 0..300 {
                e.feed("漢字 abc\r\n".as_bytes());
            }
            e.select_all();
            assert!(e.selection_text().is_some_and(|t| t.contains('c')), "{cols}x{rows}");
        }
    }

    /// 7.1.5 (audit) : la première moitié d'un caractère large effacée en première
    /// colonne laissait l'autre seule : curseur et copie débordaient (panique), donc un
    /// simple texte affiché par le serveur fermait l'application.
    #[test]
    fn v715_half_erased_wide_char_never_panics() {
        for text in
            ["漢\r\x1b[P", "😀\r\x1b[P", "漢漢a\r\x1b[3P", "\x1b[?25l漢\r\x1b[P", "漢abc\r\x1b[P\x1b[3;3H"]
        {
            let mut e = Emulator::with_defaults(GridSize { cols: 20, rows: 4 });
            e.feed(text.as_bytes());
            assert_eq!(e.cursor().0 == CursorShape::Hidden, text.contains("?25l"));
            for ty in [SelectionType::Simple, SelectionType::Semantic, SelectionType::Lines] {
                e.start_selection(ty, 0, 0, Side::Left);
                e.update_selection(5, 1, Side::Right);
                let _ = e.selection_text();
            }
            // La ligne abîmée peut être partie dans l'historique.
            e.feed("\r\n".repeat(50).as_bytes());
            e.feed(b"fin");
            e.select_all();
            assert!(e.selection_text().is_some_and(|t| t.ends_with("fin")), "{text:?}");
        }
        // Case vide en bout de ligne (caractère large passé à la ligne suivante) : rien
        // de la ligne du dessus dans la copie.
        let mut e = Emulator::with_defaults(GridSize { cols: 4, rows: 4 });
        e.feed("Zut\r\nabc漢".as_bytes());
        for (from, want) in [(0, Some("abc")), (3, None)] {
            e.start_selection(SelectionType::Simple, from, 1, Side::Left);
            e.update_selection(3, 1, Side::Right);
            assert_eq!(e.selection_text().as_deref(), want);
        }
        // Un caractère large entier : curseur sur sa première moitié, copie inchangée.
        let mut e = emu();
        e.feed("漢字\x1b[1;4H".as_bytes());
        assert_eq!(e.cursor().1, Point::new(Line(0), Column(2)));
        e.select_all();
        assert_eq!(e.selection_text().as_deref(), Some("漢字"));
    }

    /// 7.1.5 (audit) : séquences d'édition au hasard autour de caractères larges, avec
    /// tout ce que l'affichage et la copie lisent : jamais de panique.
    #[test]
    fn v715_random_editing_with_wide_chars_never_panics() {
        let mut r = Rng::new(0x715);
        let mut pick = |n: u64| usize::try_from(r.below(n)).unwrap();
        for _ in 0..400 {
            let size = |c: usize, l: usize| GridSize::clamped(c.try_into().unwrap(), l.try_into().unwrap());
            let mut e = Emulator::with_defaults(size(2 + pick(24), 1 + pick(8)));
            for _ in 0..60 {
                match pick(8) {
                    0 => drop(e.resize(size(1 + pick(30), 1 + pick(10)))),
                    1..=3 => e.feed(
                        ["漢", "漢字", "😀", "e\u{301}", "ab c", "\r", "\n", "\t", "\x1bM", "\x08"][pick(10)]
                            .as_bytes(),
                    ),
                    _ => {
                        let (n, m) = (pick(30), pick(30));
                        let end =
                            ['A', 'D', 'G', 'H', 'J', 'K', 'L', 'M', 'P', 'X', '@', 'S', 'T', 'r'][pick(14)];
                        e.feed(format!("\x1b[{n};{m}{end}").as_bytes());
                    }
                }
                let _ = (e.cursor(), e.select_command(), e.cut_keys(false));
                let ty = [SelectionType::Simple, SelectionType::Semantic, SelectionType::Lines][pick(3)];
                e.start_selection(ty, pick(24), pick(8), Side::Left);
                e.update_selection(pick(24), pick(8), Side::Right);
                let _ = e.selection_text();
                e.select_all();
                let _ = e.selection_text();
            }
        }
    }

    fn cell(e: &Emulator, line: i32, col: usize) -> alacritty_terminal::term::cell::Cell {
        e.term.grid()[Point::new(Line(line), Column(col))].clone()
    }

    fn row_text(e: &Emulator, line: i32) -> String {
        (0..usize::from(e.size().cols)).map(|c| cell(e, line, c).c).collect::<String>().trim_end().to_owned()
    }

    #[test]
    fn colors_16_256_truecolor() {
        let mut e = emu();
        e.feed(b"\x1b[31mR\x1b[1;92mG\x1b[0m\x1b[38;5;196mI\x1b[38;2;1;2;3mT\x1b[48;2;4;5;6mB");
        assert_eq!(cell(&e, 0, 0).fg, Color::Named(NamedColor::Red));
        assert_eq!(cell(&e, 0, 1).fg, Color::Named(NamedColor::BrightGreen));
        assert!(cell(&e, 0, 1).flags.contains(Flags::BOLD));
        assert_eq!(cell(&e, 0, 2).fg, Color::Indexed(196));
        assert_eq!(cell(&e, 0, 3).fg, Color::Spec(Rgb { r: 1, g: 2, b: 3 }));
        assert_eq!(cell(&e, 0, 4).bg, Color::Spec(Rgb { r: 4, g: 5, b: 6 }));
    }

    #[test]
    fn attributes_cursor_erase() {
        let mut e = emu();
        e.feed(b"\x1b[4mU\x1b[24m\x1b[7mI\x1b[0m");
        assert!(cell(&e, 0, 0).flags.contains(Flags::UNDERLINE));
        assert!(cell(&e, 0, 1).flags.contains(Flags::INVERSE));
        e.feed(b"\x1b[5;10HX");
        assert_eq!(cell(&e, 4, 9).c, 'X');
        e.feed(b"\x1b[2J");
        assert_eq!(cell(&e, 4, 9).c, ' ');
        e.feed(b"abc\x1b[1;1H\x1b[K");
        assert_eq!(row_text(&e, 0), "");
    }

    #[test]
    fn alternate_screen_and_scrollback() {
        let mut e = emu();
        e.feed(b"principal");
        e.feed(b"\x1b[?1049h");
        assert!(e.mode().contains(TermMode::ALT_SCREEN));
        e.feed(b"\x1b[Halt");
        assert_eq!(row_text(&e, 0), "alt");
        e.feed(b"\x1b[?1049l");
        assert!(!e.mode().contains(TermMode::ALT_SCREEN));
        assert_eq!(row_text(&e, 0), "principal");
        for i in 0..100 {
            e.feed(format!("ligne {i}\r\n").as_bytes());
        }
        assert!(e.term.grid().history_size() > 0);
    }

    #[test]
    fn wide_chars() {
        let mut e = emu();
        e.feed("日本".as_bytes());
        assert!(cell(&e, 0, 0).flags.contains(Flags::WIDE_CHAR));
        assert!(cell(&e, 0, 1).flags.contains(Flags::WIDE_CHAR_SPACER));
        assert_eq!(cell(&e, 0, 2).c, '本');
    }

    /// V3 B6 (revue) : aucune réponse ne renvoie au distant un contenu qu'il contrôle.
    #[test]
    fn no_reply_echoes_remote_content() {
        let mut e = emu();
        e.feed(b"\x1b]2;PWNED\x07\x1b[21t\x1b[20t\x1bP$qm\x1b\\\x1bP+q544e\x1b\\\x05\x1b]52;c;?\x07\x1b[?u");
        assert!(e.take_pending().0.is_empty());
        // Réponses autorisées : numériques/constantes seulement.
        e.feed(b"\x1b]2;PWNED\x07\x1b[18t\x1b[14t\x1b[?2004$p\x1b[4$p\x1b]4;1;?\x07\x1b]11;?\x1b\\");
        let reply = e.take_pending().0;
        assert!(reply.starts_with(b"\x1b[8;24;80t\x1b[4;0;0t\x1b[?2004;2$y\x1b[4;2$y"), "{reply:?}");
        assert!(!reply.windows(5).any(|w| w == b"PWNED"));
        assert!(reply.iter().all(|b| b"\x1b[]?;:$/\\\x070123456789abcdefrgbty".contains(b)), "{reply:?}");
    }

    /// V3 B6 (revue) : REP et caractères de largeur nulle : mémoire bornée.
    #[test]
    fn rep_and_zero_width_are_bounded() {
        let zw = |e: &Emulator, l: i32, c: usize| cell(e, l, c).zerowidth().map_or(0, <[char]>::len);
        let mut e = emu();
        e.feed("a\u{301}".as_bytes());
        for _ in 0..10 {
            e.feed(b"\x1b[65535b");
        }
        assert!(zw(&e, 0, 0) <= 16, "{}", zw(&e, 0, 0));
        // Flot de diacritiques sans caractère de base : au plus 16 par cellule.
        let mut e = emu();
        e.feed("x".as_bytes());
        e.feed("\u{301}".repeat(10_000).as_bytes());
        assert!(zw(&e, 0, 0) <= 16);
        // REP d'un caractère normal : borné à 1 000 (≤ 13 lignes d'historique en 80 colonnes).
        let mut e = emu();
        e.feed(b"x\x1b[65535b");
        assert!(e.term.grid().history_size() <= 13, "{}", e.term.grid().history_size());
        // Usage légitime (ncurses) intact : « x » + REP 4 = 5 « x ».
        let mut e = emu();
        e.feed(b"x\x1b[4bY");
        assert_eq!(row_text(&e, 0), "xxxxxY");
        // CSI trop longue (zéros de tête) : annulée, pas de répétition géante.
        let mut e = emu();
        let mut long = b"x\x1b[".to_vec();
        long.extend(std::iter::repeat_n(b'0', 300));
        long.extend_from_slice(b"65535bZ");
        e.feed(&long);
        assert!(e.term.grid().history_size() <= 13);
        // Contrôle au milieu de la CSI : la borne s'applique quand même.
        let mut e = emu();
        e.feed(b"x\x1b[655\x0735b");
        assert!(e.term.grid().history_size() <= 13);
        // Séquences longues légitimes (SGR truecolor fond + texte) intactes.
        let mut e = emu();
        e.feed(b"\x1b[0;1;4;38;2;255;255;255;48;2;10;20;30mT");
        assert_eq!(cell(&e, 0, 0).bg, Color::Spec(Rgb { r: 10, g: 20, b: 30 }));
    }

    /// V3 B6 (revue) : OSC 8 sans effet (aucun hyperlien stocké).
    #[test]
    fn osc8_hyperlinks_dropped() {
        let mut e = emu();
        e.feed(b"\x1b]8;;https://x\x1b\\X\x1b]8;;\x07Y");
        assert_eq!(cell(&e, 0, 0).c, 'X');
        assert!(cell(&e, 0, 0).hyperlink().is_none());
        assert_eq!(cell(&e, 0, 1).c, 'Y');
        assert!(e.take_pending().0.is_empty());
        // Un titre reste accepté après.
        e.feed(b"\x1b]2;ok\x07");
        assert_eq!(e.take_pending().1, Some(Some("ok".into())));
    }

    #[test]
    fn titles_and_osc52() {
        let mut e = emu();
        e.feed(b"\x1b]0;mon titre\x07");
        assert_eq!(e.take_pending().1, Some(Some("mon titre".into())));
        // Caractères de mise en forme bidi retirés ; ESC termine l'OSC.
        e.feed("\x1b]2;a\u{202E}b\x1b\\".as_bytes());
        assert_eq!(e.take_pending().1, Some(Some("ab".into())));
        e.feed(b"\x1b]2;a\x1b[31mb\x07");
        assert_eq!(e.take_pending().1, Some(Some("a".into())));
        // OSC 52 : ni stockage ni lecture du presse-papiers, aucune réponse.
        e.feed(b"\x1b]52;c;aGVsbG8=\x07\x1b]52;c;?\x07");
        let (reply, _, _) = e.take_pending();
        assert!(reply.is_empty());
        // Titre énorme : ignoré, mémoire bornée.
        let mut big = b"\x1b]0;".to_vec();
        big.extend(std::iter::repeat_n(b'x', 100_000));
        big.push(7);
        e.feed(&big);
        assert_eq!(e.take_pending().1, None);
    }

    #[test]
    fn dsr_da_replies() {
        let mut e = emu();
        e.feed(b"\x1b[3;4H\x1b[6n");
        assert_eq!(e.take_pending().0, b"\x1b[3;4R".to_vec());
        e.feed(b"\x1b[c");
        assert!(e.take_pending().0.starts_with(b"\x1b[?"));
        e.feed(b"\x1b[5n");
        assert_eq!(e.take_pending().0, b"\x1b[0n".to_vec());
    }

    #[test]
    fn modes_bracketed_and_app_cursor() {
        let mut e = emu();
        e.feed(b"\x1b[?2004h\x1b[?1h\x1b[?1006h\x1b[?1000h");
        let m = e.mode();
        assert!(m.contains(TermMode::BRACKETED_PASTE));
        assert!(m.contains(TermMode::APP_CURSOR));
        assert!(m.contains(TermMode::SGR_MOUSE));
        assert!(m.contains(TermMode::MOUSE_REPORT_CLICK));
        e.feed(b"\x1b[?2004l\x1b[?1l");
        assert!(!e.mode().contains(TermMode::BRACKETED_PASTE));
    }

    #[test]
    fn resize_changes_grid() {
        let mut e = emu();
        assert!(e.resize(GridSize { cols: 200, rows: 60 }));
        assert!(!e.resize(GridSize { cols: 200, rows: 60 }));
        assert_eq!(e.term.grid().columns(), 200);
        assert_eq!(GridSize::clamped(0, 100_000), GridSize { cols: MIN_COLS, rows: MAX_ROWS });
    }

    #[test]
    fn random_input_never_panics_and_is_bounded() {
        let mut e = emu();
        let mut rng = Rng::new(0x5eed);
        let alphabet = b"\x1b[];?0123456789;mHJKhlP\x07\\\x9b\x90\x9d";
        let mut total = 0usize;
        while total < 10 * 1024 * 1024 {
            let chunk = if rng.below(2) == 0 { rng.bytes(8192) } else { rng.texty(8192, alphabet) };
            total += chunk.len();
            e.feed(&chunk);
            let _ = e.take_pending();
        }
        // Scrollback borné par la configuration.
        assert!(e.term.grid().history_size() <= DEFAULT_SCROLLBACK);
        assert!(e.scratch.capacity() <= 256 * 1024);
    }
}

#[cfg(test)]
mod selection_tests {
    use super::*;

    #[test]
    fn select_copy_and_scroll() {
        let mut e = Emulator::with_defaults(GridSize { cols: 40, rows: 5 });
        e.feed(b"hello world\r\nseconde ligne\r\n");
        e.start_selection(SelectionType::Simple, 0, 0, Side::Left);
        e.update_selection(4, 0, Side::Right);
        assert_eq!(e.selection_text().as_deref(), Some("hello"));
        e.start_selection(SelectionType::Semantic, 8, 0, Side::Left);
        assert_eq!(e.selection_text().as_deref(), Some("world"));
        e.start_selection(SelectionType::Lines, 0, 1, Side::Left);
        assert_eq!(e.selection_text().as_deref(), Some("seconde ligne\n"));
        e.clear_selection();
        assert_eq!(e.selection_text(), None);
        // Coordonnées hors grille : bornées, jamais de panique.
        e.start_selection(SelectionType::Simple, 999, 999, Side::Left);
        e.update_selection(usize::MAX, usize::MAX, Side::Right);
        let _ = e.selection_text();
        for i in 0..20 {
            e.feed(format!("l{i}\r\n").as_bytes());
        }
        e.scroll_lines(3);
        assert_eq!(e.display_offset(), 3);
        e.scroll_lines(i32::MAX);
        assert!(e.display_offset() <= e.term.grid().history_size());
        e.scroll_to_bottom();
        assert_eq!(e.display_offset(), 0);
    }
}
