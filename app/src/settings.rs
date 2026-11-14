//! Réglages enregistrés dans `<data>\settings.json` (lecture tolérante,
//! écriture atomique). Toute valeur hors bornes est ramenée à une valeur sûre.

use std::path::Path;

use serde::{Deserialize, Serialize};
use sshclient_core::appfile;
use sshclient_core::limits::{
    DEFAULT_FONT_PX, DEFAULT_PARALLEL_TRANSFERS, DEFAULT_SCROLLBACK, MAX_APP_FILE_BYTES, MAX_FONT_PX,
    MAX_PARALLEL_TRANSFERS, MAX_SCROLLBACK, MIN_FONT_PX, MIN_PARALLEL_TRANSFERS,
};
use sshclient_core::ports::FileReplacer;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
    pub window_width: u32,
    pub window_height: u32,
    pub maximized: bool,
    /// 0 un seul groupe, 1 côte à côte, 2 superposé.
    pub layout: u8,
    pub ratio: f32,
    pub sidebar_visible: bool,
    pub show_hidden: bool,
    pub font_px: u16,
    pub scrollback: usize,
    pub parallel_transfers: u8,
    pub preserve_mtime: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            window_x: None,
            window_y: None,
            window_width: 1200,
            window_height: 760,
            maximized: false,
            layout: 0,
            ratio: 0.5,
            sidebar_visible: true,
            show_hidden: false,
            font_px: DEFAULT_FONT_PX,
            scrollback: DEFAULT_SCROLLBACK,
            parallel_transfers: DEFAULT_PARALLEL_TRANSFERS,
            preserve_mtime: true,
        }
    }
}

impl Settings {
    /// Ramène chaque valeur dans ses bornes (fichier édité à la main, hostile…).
    pub fn sanitized(mut self) -> Self {
        let d = Settings::default();
        self.window_width = self.window_width.clamp(400, 16_000);
        self.window_height = self.window_height.clamp(300, 16_000);
        let pos_ok = |v: Option<i32>| v.filter(|p| (-32_000..=32_000).contains(p));
        self.window_x = pos_ok(self.window_x);
        self.window_y = pos_ok(self.window_y);
        if self.layout > 2 {
            self.layout = d.layout;
        }
        if !self.ratio.is_finite() {
            self.ratio = d.ratio;
        }
        self.ratio = self.ratio.clamp(0.15, 0.85);
        self.font_px = self.font_px.clamp(MIN_FONT_PX, MAX_FONT_PX);
        self.scrollback = self.scrollback.min(MAX_SCROLLBACK);
        self.parallel_transfers =
            self.parallel_transfers.clamp(MIN_PARALLEL_TRANSFERS, MAX_PARALLEL_TRANSFERS);
        self
    }

    /// Charge ; fichier corrompu → mis de côté, valeurs par défaut, message.
    pub fn load(path: &Path) -> (Settings, Option<String>) {
        let l = appfile::load_json_tolerant::<Settings>(path, MAX_APP_FILE_BYTES);
        (l.value.sanitized(), l.warning)
    }

    pub fn save(&self, path: &Path, replacer: &dyn FileReplacer) -> std::io::Result<()> {
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        appfile::write_atomic(path, &json, replacer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sshclient_core::ports::RenameReplacer;
    use sshclient_core::testutil::{Rng, TempDir};

    #[test]
    fn roundtrip_and_bounds() {
        let d = TempDir::new("settings");
        let p = d.path().join("settings.json");
        let mut s = Settings { font_px: 18, layout: 1, ratio: 0.3, ..Settings::default() };
        s.save(&p, &RenameReplacer).unwrap();
        let (l, w) = Settings::load(&p);
        assert!(w.is_none());
        assert_eq!(l, s);
        s.font_px = 60_000;
        s.layout = 200;
        s.ratio = f32::NAN;
        s.parallel_transfers = 0;
        s.scrollback = usize::MAX;
        s.window_x = Some(i32::MIN);
        let c = s.sanitized();
        assert_eq!(c.font_px, MAX_FONT_PX);
        assert_eq!(c.layout, 0);
        assert!((c.ratio - 0.5).abs() < f32::EPSILON);
        assert_eq!(c.parallel_transfers, MIN_PARALLEL_TRANSFERS);
        assert_eq!(c.scrollback, MAX_SCROLLBACK);
        assert_eq!(c.window_x, None);
    }

    #[test]
    fn corrupt_or_hostile_files_never_crash() {
        let d = TempDir::new("settings2");
        let p = d.path().join("settings.json");
        let mut rng = Rng::new(7);
        let cases: Vec<Vec<u8>> = vec![
            b"".to_vec(),
            b"{".to_vec(),
            b"{\"font_px\": 99999999999999999999}".to_vec(),
            b"{\"ratio\": 1e309}".to_vec(),
            b"{\"layout\": -1}".to_vec(),
            vec![0xff, 0xfe, 0xfd],
            rng.bytes(5000),
            rng.texty(5000, b"{}[]\":,0123456789truefalsenull"),
        ];
        for c in cases {
            std::fs::write(&p, &c).unwrap();
            let (s, _) = Settings::load(&p);
            assert_eq!(s.clone().sanitized(), s);
        }
        // Trop gros : refusé et mis de côté.
        std::fs::write(&p, vec![b' '; 2 * 1024 * 1024]).unwrap();
        let (s, w) = Settings::load(&p);
        assert_eq!(s, Settings::default());
        assert!(w.unwrap().contains("corrompu"));
        // Champs inconnus ignorés, valeurs partielles complétées.
        std::fs::write(&p, b"{\"inconnu\": 1, \"font_px\": 20}").unwrap();
        assert_eq!(Settings::load(&p).0.font_px, 20);
    }
}
