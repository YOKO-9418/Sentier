//! V5.2 — langue et formats : état de l'interface RÉELLE (UI Slint +
//! contrôleur) en headless. Un seul banc par processus (plateforme Slint
//! globale ; la langue du processus est globale : aucun autre test ici).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use sshclient_core::display::{self, DateFmt, DecimalSep, Lang, LangPref, SizeUnits, TimeFmt};

#[test]
fn v52_ui_state() {
    let h = Harness::new("ui-state-v52");
    prefs_dialog_roundtrip_and_hot_switch(&h);
}

/// Réglages : les 5 listes reflètent les réglages à l'ouverture, « Appliquer »
/// les enregistre et bascule la langue et les formats à chaud (une seule
/// remise en forme) ; valeurs d'indice hostiles → « Automatique ».
fn prefs_dialog_roundtrip_and_hot_switch(h: &Harness) {
    // Point de départ explicite (le banc peut tourner en anglais).
    h.app.apply_display_prefs(display::Prefs { lang: LangPref::Fr, ..display::Prefs::default() });
    assert_eq!(display::lang(), Lang::Fr);
    h.app.prefs_open();
    h.pump(50);
    assert!(h.ui.get_prefs_visible());
    assert_eq!(h.ui.get_prefs_lang(), LangPref::Fr.index(), "réglage courant affiché");
    h.ui.set_prefs_lang(LangPref::EnUs.index());
    h.ui.set_prefs_date(DateFmt::Iso.index());
    h.ui.set_prefs_time(TimeFmt::H24.index());
    h.ui.set_prefs_units(SizeUnits::Binary.index());
    h.ui.set_prefs_sep(DecimalSep::Comma.index());
    h.app.prefs_apply();
    h.pump(50);
    assert!(!h.ui.get_prefs_visible());
    let r = display::current();
    assert_eq!(
        (r.lang, r.date, r.time, r.units, r.sep),
        (Lang::EnUs, DateFmt::Iso, TimeFmt::H24, SizeUnits::Binary, DecimalSep::Comma)
    );
    let s = h.app.settings_snapshot();
    assert_eq!(s.lang, LangPref::EnUs);
    assert_eq!(s.date_format, DateFmt::Iso);
    // Réouverture : les listes montrent les valeurs enregistrées.
    h.app.prefs_open();
    h.pump(50);
    assert_eq!(h.ui.get_prefs_lang(), LangPref::EnUs.index());
    assert_eq!(h.ui.get_prefs_date(), DateFmt::Iso.index());
    // Indices hostiles (UI contournée) : « Automatique ».
    h.ui.set_prefs_lang(-7);
    h.ui.set_prefs_date(99);
    h.ui.set_prefs_time(i32::MAX);
    h.ui.set_prefs_units(i32::MIN);
    h.ui.set_prefs_sep(3);
    h.app.prefs_apply();
    h.pump(50);
    let s = h.app.settings_snapshot();
    assert_eq!(s.display_prefs(), display::Prefs::default());
    // Retour au français explicite (les autres tests du banc l'attendent).
    h.app.apply_display_prefs(display::Prefs { lang: LangPref::Fr, ..display::Prefs::default() });
    h.pump(50);
    assert_eq!(display::lang(), Lang::Fr);
}
