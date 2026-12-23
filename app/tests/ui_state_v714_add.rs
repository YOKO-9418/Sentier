//! 7.1.4 (retours de l'utilisateur) : bouton « + » de la barre d'onglets et
//! limite de sessions du serveur.
//!
//! - « + » d'un groupe : menu « Terminal SSH » / « Fichiers SFTP » sur la
//!   session de l'onglet actif du groupe (groupe vide : celle de l'autre
//!   groupe), puis « Autre session… » (palette réduite aux sessions) ; l'onglet
//!   s'ouvre dans le groupe du « + », sur la connexion existante ; avec deux
//!   groupes, les boutons de la liste écrivent leur cible (le groupe actif).
//! - Serveur limité à 2 sessions par connexion (`MaxSessions`) : deux vues de
//!   trop, coup sur coup, sont rouvertes sur UNE nouvelle connexion ; la
//!   connexion pleine n'est plus proposée, puis de nouveau après une fermeture ;
//!   aucune reprise verrouillée, pour une session supprimée, ni sans autre vue
//!   réellement ouverte sur la connexion (audit) ; une vue ouverte pendant
//!   l'établissement attend la connexion en cours ; un shell terminé rend la
//!   connexion de nouveau disponible (ré-audit).
//!
//! Vraie connexion au serveur de test de `core` (clé sans phrase de passe dans
//! le dossier `.ssh` du banc, hôte connu). Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

#[path = "../../core/tests/common/mod.rs"]
mod common;

use harness::Harness;
use slint::{ComponentHandle, Model};
use sshclient_app::controller::tabs::{NewTab, TabKind};
use sshclient_app::term::session::TermCmd;
use sshclient_core::testutil::TempDir;

fn ids(h: &Harness) -> Vec<String> {
    let m = h.ui.get_ctx_menu_entries();
    (0..m.row_count()).filter_map(|i| m.row_data(i)).map(|e| e.id.to_string()).collect()
}

/// Vue prête : terminal relié à son shell, ou session SFTP ouverte.
fn ready(h: &Harness, id: u64) -> bool {
    let st = h.app.st.borrow();
    st.tabs.iter().find(|t| t.id == id).is_some_and(|t| match &t.kind {
        TabKind::Term(x) => x.tx.is_some(),
        TabKind::Files(f) => f.sftp.is_some(),
    })
}

fn conn_of(h: &Harness, id: u64) -> u64 {
    h.app.st.borrow().tabs.iter().find(|t| t.id == id).map(|t| t.conn_id).unwrap()
}

fn banner(h: &Harness, id: u64) -> String {
    h.app.st.borrow().tabs.iter().find(|t| t.id == id).map(|t| t.banner.clone()).unwrap_or_default()
}

fn conns(h: &Harness) -> usize {
    h.app.st.borrow().conns.len()
}

#[test]
fn v714_add_button_and_session_limit() {
    let h = Harness::new("v714-add");

    // Serveur limité à 2 sessions par connexion ; session « demo » du banc dirigée
    // vers lui (clé par défaut du dossier `.ssh`, hôte connu : aucune question).
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let d = TempDir::new("v714-add-srv");
    let ssh = h.app.ctx.ssh_dir.clone();
    let (_key, public) = common::write_key(&ssh, "id_ed25519", None);
    let srv = rt.block_on(common::TestServer::start(common::ServerOpts {
        authorized: vec![public],
        sftp_root: Some(d.path().to_path_buf()),
        max_sessions: 2,
        ..Default::default()
    }));
    std::fs::write(
        ssh.join("config"),
        format!(
            "Host demo\r\n    HostName 127.0.0.1\r\n    Port {}\r\n    User {}\r\n    IdentityAgent none\r\n",
            srv.port,
            common::USER
        ),
    )
    .unwrap();
    std::fs::write(
        ssh.join("known_hosts"),
        format!("[127.0.0.1]:{} {}\n", srv.port, srv.host_public().to_openssh().unwrap()),
    )
    .unwrap();

    // 1. Aucun onglet : « + » ne propose que « Autre session… » ; la palette
    //    ne liste alors que les sessions (terminal, fichiers).
    h.app.tab_add_menu(0, 10.0, 10.0);
    assert_eq!(ids(&h), ["other"]);
    h.app.menu_activated("other");
    assert!(h.wait_for(2000, || h.ui.get_palette_visible()));
    let rows = h.ui.get_palette_rows();
    let labels: Vec<String> =
        (0..rows.row_count()).filter_map(|i| rows.row_data(i)).map(|r| r.label.into()).collect();
    assert_eq!(labels.len(), 2, "{labels:?}");
    assert!(labels.iter().all(|l| l.contains("demo")), "{labels:?}");
    h.app.palette_close();
    h.pump(300);
    // Audit : deux groupes, B (vide) rendu actif, retour à un seul groupe :
    // A redevient le groupe actif (avant : B, et la vue suivante rouvrait deux
    // groupes) ; aucune cible écrite avec un seul groupe.
    h.app.layout_changed(1);
    h.app.group_activated(1);
    assert!(!h.ui.get_open_side().is_empty());
    h.app.layout_changed(0);
    assert_eq!(h.app.st.borrow().active_group, 0);
    assert!(h.ui.get_open_side().is_empty());

    // 2. Premier terminal (groupe A), vraie connexion ; AVANT qu'elle soit
    //    établie, « + » du groupe B (vide) : session de l'onglet actif de A ;
    //    « Fichiers SFTP » ouvre DANS B et ATTEND la connexion en cours (ré-audit :
    //    avant, une seconde connexion et une seconde authentification).
    h.app.open_session("demo", NewTab::Terminal, false, 0);
    let a = h.app.active_tab(0).unwrap();
    h.app.tab_add_menu(1, 10.0, 10.0);
    assert_eq!(ids(&h), ["terminal", "files", "", "other"]);
    let m = h.ui.get_ctx_menu_entries();
    assert!(m.row_data(0).unwrap().label.contains("demo"));
    assert!(m.row_data(2).unwrap().separator);
    h.app.menu_activated("files");
    let b = h.app.active_tab(1).expect("onglet ouvert dans le groupe B");
    assert_ne!(h.ui.get_layout(), 0, "groupe B affiché");
    assert_eq!(conns(&h), 1, "une seule connexion en cours");
    assert!(h.wait_for(15000, || ready(&h, a)), "terminal sur la connexion A");
    assert!(h.wait_for(15000, || ready(&h, b)), "fichiers sur la connexion A");
    let conn_a = conn_of(&h, a);
    assert_eq!(conn_of(&h, b), conn_a);
    assert_eq!(conns(&h), 1);
    assert!(h.app.st.borrow().groups[0].order == [a]);
    // Boutons de la liste et double-clic : cible écrite = groupe actif (B,
    // celui du dernier onglet ouvert) ; un clic dans A la change.
    let side_b = h.ui.get_open_side();
    assert!(!side_b.is_empty(), "deux groupes : cible écrite");
    assert_eq!(h.app.st.borrow().active_group, 1);
    // Retour de test : SURVOLER le terminal de A le rendait actif (et lui donnait
    // le clavier), alors que le premier APPUI, avalé par le champ de focus,
    // n'atteignait pas le terminal. Vrais évènements pointeur : survol = rien ;
    // appui = A actif ; le contrôleur ne réagit qu'à l'appui.
    {
        use slint::platform::{PointerEventButton, WindowEvent};
        use slint::LogicalPosition;
        // Le menu « + » ouvert plus haut (ligne activée par le contrôleur, sans
        // clic) couvre encore la fenêtre : fermé comme par un vrai clic sur une
        // ligne, pour que survol et appui atteignent le terminal.
        h.app.menu_close();
        h.pump(50);
        let w = h.ui.window();
        let p = LogicalPosition::new(400.0, 360.0);
        for x in [380.0, 400.0, 420.0, 400.0] {
            w.dispatch_event(WindowEvent::PointerMoved { position: LogicalPosition::new(x, 360.0) });
        }
        h.pump(50);
        assert_eq!(h.app.st.borrow().active_group, 1, "survol du terminal de A : groupe inchangé");
        h.app.term_mouse(0, 2, 3, 10.0, 10.0, false, false, false);
        h.app.term_mouse(0, 1, 0, 10.0, 10.0, false, false, false);
        assert_eq!(h.app.st.borrow().active_group, 1, "mouvement, relâchement : groupe inchangé");
        w.dispatch_event(WindowEvent::PointerPressed { position: p, button: PointerEventButton::Left });
        w.dispatch_event(WindowEvent::PointerReleased { position: p, button: PointerEventButton::Left });
        h.pump(50);
        assert_eq!(h.app.st.borrow().active_group, 0, "premier appui sur le terminal de A : A actif");
    }
    h.app.group_activated(0);
    let side_a = h.ui.get_open_side();
    assert!(!side_a.is_empty() && side_a != side_b, "{side_a} / {side_b}");
    assert_eq!(h.app.st.borrow().active_group, 0);
    // Superposé : autre cible (haut / bas) ; retour côte à côte.
    h.app.layout_changed(2);
    let side_top = h.ui.get_open_side();
    assert!(!side_top.is_empty() && side_top != side_a && side_top != side_b, "{side_top}");
    h.app.layout_changed(1);
    assert_eq!(h.ui.get_open_side(), side_a);

    // 4. Deux vues de plus, coup sur coup (« + » du groupe A > Terminal, deux
    //    fois) : refusées par le serveur (2 sessions au plus), rouvertes sur UNE
    //    SEULE nouvelle connexion (audit M1 : avant, une connexion et une
    //    authentification par vue refusée), dans A, sans erreur affichée.
    h.app.tab_add_menu(0, 10.0, 10.0);
    h.app.menu_activated("terminal");
    let c = h.app.active_tab(0).unwrap();
    h.app.tab_add_menu(0, 10.0, 10.0);
    h.app.menu_activated("terminal");
    let c2 = h.app.active_tab(0).unwrap();
    assert!(c != a && c2 != c);
    assert!(h.wait_for(15000, || ready(&h, c) && ready(&h, c2)), "vues rouvertes sur une autre connexion");
    assert!(srv.events.contains("session refusée"), "la limite du serveur a joué");
    let conn_c = conn_of(&h, c);
    assert_ne!(conn_c, conn_a);
    assert_eq!(conn_of(&h, c2), conn_c);
    assert_eq!(conns(&h), 2, "une seule nouvelle connexion");
    assert!(h.app.st.borrow().full_conns.contains(&conn_a));
    assert!(h.app.st.borrow().groups[0].order == [a, c, c2]);
    assert!(h.app.st.borrow().tabs.iter().all(|t| t.banner.is_empty()), "aucune erreur affichée");

    // 5. Refus sans reprise (tests négatifs de l'audit) : la connexion C est
    //    pleine (2 sessions) ; une vue de plus démarrée dessus est refusée et
    //    AUCUNE connexion n'est ouverte, le refus s'affiche.
    let arc_c = h.app.st.borrow().conns.iter().find(|x| x.id == conn_c).and_then(|x| x.conn.clone()).unwrap();
    let refused = |label: &str| {
        let x = h.app.create_tab(conn_c, "demo", NewTab::Terminal, 0);
        h.app.start_tab(x, std::sync::Arc::clone(&arc_c));
        assert!(h.wait_for(15000, || !banner(&h, x).is_empty()), "{label} : refus affiché");
        assert!(banner(&h, x).contains("MaxSessions"), "{label} : {}", banner(&h, x));
        h.pump(200);
        assert_eq!(conns(&h), 2, "{label} : aucune nouvelle connexion");
        assert_eq!(conn_of(&h, x), conn_c);
        x
    };
    // 5a. Application verrouillée (audit F) : aucune connexion sans geste.
    h.app.lock_now();
    h.pump(60);
    let x = refused("verrouillée");
    h.app.lock_hello();
    assert!(h.wait_for(5000, || h.ui.get_unlocked()));
    // Vue fermée sans avoir tenu de session : C reste écartée (audit, Info).
    h.app.remove_tab(x);
    assert!(h.app.st.borrow().full_conns.contains(&conn_c));
    // 5b. Session supprimée de la liste (audit F) : jamais de connexion vers
    //     l'alias pris comme nom d'hôte.
    let saved = std::mem::take(&mut h.app.st.borrow_mut().sessions);
    let x = refused("session supprimée");
    h.app.st.borrow_mut().sessions = saved;
    h.app.remove_tab(x);
    // 5c. Aucune AUTRE vue réellement ouverte sur la connexion (audit F) : pas
    //     un manque de place prouvé, jamais relancée. Les terminaux de C sont
    //     marqués « sans session » (émetteurs gardés : leurs shells restent
    //     ouverts sur le serveur, C reste pleine).
    let k1 = h.app.with_term(c, |t| t.tx.take()).unwrap();
    let k2 = h.app.with_term(c2, |t| t.tx.take()).unwrap();
    let x = refused("aucune autre vue ouverte");
    h.app.with_term(c, |t| t.tx = k1);
    h.app.with_term(c2, |t| t.tx = k2);
    h.app.remove_tab(x);
    // 5d. Ré-audit : un shell de C se termine (« exit ») : son canal est fermé,
    //     C a de nouveau de la place et redevient proposée (avant : écartée
    //     jusqu'à la fermeture d'une vue encore vivante).
    assert!(h.app.st.borrow().full_conns.contains(&conn_c));
    let tx = h.app.with_term(c, |t| t.tx.clone()).flatten().unwrap();
    assert!(tx.try_send(TermCmd::Input(b"exit\r".to_vec())).is_ok());
    assert!(h.wait_for(15000, || !banner(&h, c).is_empty()), "session terminée");
    assert!(!h.app.st.borrow().full_conns.contains(&conn_c));

    // 6. Une vue de A se ferme : A de nouveau proposée ; la vue suivante y va
    //    (fermeture du canal attendue côté serveur).
    let closed = || srv.events.all().iter().filter(|e| e.as_str() == "session fermée").count();
    let before = closed();
    h.app.remove_tab(b);
    assert!(!h.app.st.borrow().full_conns.contains(&conn_a));
    assert!(h.wait_for(15000, || closed() > before), "session SFTP fermée sur le serveur");
    h.app.open_session("demo", NewTab::Terminal, false, 0);
    let e = h.app.active_tab(0).unwrap();
    assert_eq!(conn_of(&h, e), conn_a);
    assert!(h.wait_for(15000, || ready(&h, e)));
    assert_eq!(conns(&h), 2);

    for id in [a, c, c2, e] {
        h.app.remove_tab(id);
    }
    h.pump(300);
    assert_eq!(conns(&h), 0, "connexions libérées");
    assert!(h.app.st.borrow().full_conns.is_empty());
    // Un seul groupe : boutons sans cible écrite.
    assert_eq!(h.ui.get_layout(), 0);
    assert!(h.ui.get_open_side().is_empty());
}
