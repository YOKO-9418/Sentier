//! Tunnels (V2-F4) : « Local » (`-L`) et « SOCKS » (`-D`) seulement.
//!
//! - Écoute sur 127.0.0.1 UNIQUEMENT ; port local vérifié libre au démarrage.
//! - Chaque connexion locale ouvre un canal `direct-tcpip` sur la connexion
//!   SSH de la session ; ≤ `MAX_TUNNEL_CONNECTIONS` simultanées (au-delà :
//!   connexion refusée aussitôt).
//! - Copie bidirectionnelle à tampons FIXES ; arrêt de tout à l'arrêt du
//!   tunnel ou à la fermeture de la connexion SSH.
//! - Démarrage manuel uniquement (jamais automatique).

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::appfile;
use crate::display::tr;
use crate::limits::{
    MAX_APP_FILE_BYTES, MAX_TUNNELS, MAX_TUNNEL_CONNECTIONS, SOCKS_HANDSHAKE_TIMEOUT, TUNNEL_COPY_BUFFER,
};
use crate::meta::clean_name;
use crate::ports::FileReplacer;
use crate::socks;
use crate::ssh::{ConnState, Connection};
use crate::tr_fmt;

/// Pause après un `accept` en erreur.
const ACCEPT_RETRY: std::time::Duration = std::time::Duration::from_millis(200);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TunnelKind {
    #[serde(rename = "local")]
    #[default]
    Local,
    #[serde(rename = "socks")]
    Socks,
}

/// Un tunnel (format de `tunnels.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TunnelSpec {
    pub id: u64,
    pub nom: String,
    pub session: String,
    #[serde(rename = "type")]
    pub kind: TunnelKind,
    pub port_local: u16,
    /// Cible vue du serveur (Local) : `^[A-Za-z0-9._-]+$` ou IPv4.
    #[serde(default)]
    pub cible: String,
    #[serde(default)]
    pub port_cible: u16,
    /// SOCKS (V3) : authentification RFC 1929 exigée (défaut VRAI, y compris
    /// quand le champ est absent d'un ancien fichier). Sans effet pour Local.
    #[serde(default = "default_auth")]
    pub auth: bool,
}

fn default_auth() -> bool {
    true
}

impl Default for TunnelSpec {
    fn default() -> Self {
        TunnelSpec {
            id: 0,
            nom: String::new(),
            session: String::new(),
            kind: TunnelKind::Local,
            port_local: 0,
            cible: String::new(),
            port_cible: 0,
            auth: true,
        }
    }
}

/// Cible acceptable : nom `^[A-Za-z0-9._-]+$` (sans `-` initial) ou IPv4.
pub fn target_ok(t: &str) -> bool {
    !t.is_empty()
        && t.len() <= 255
        && !t.starts_with('-')
        && (t.parse::<Ipv4Addr>().is_ok()
            || t.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)))
}

pub fn validate(t: &TunnelSpec) -> Result<TunnelSpec, String> {
    let nom = clean_name(&t.nom).map_err(|e| tr_fmt!("nom : {e}", "name: {e}"))?;
    if nom.is_empty() {
        return Err(tr("nom : obligatoire", "name: required").into());
    }
    let session = t.session.trim().to_owned();
    if session.is_empty() || session.len() > 256 || session.chars().any(char::is_control) {
        return Err(tr("session : alias invalide", "session: invalid alias").into());
    }
    if t.port_local == 0 {
        return Err(tr("port local : 1 à 65535", "local port: 1 to 65535").into());
    }
    let (cible, port_cible) = match t.kind {
        TunnelKind::Local => {
            let c = t.cible.trim().to_owned();
            if !target_ok(&c) {
                return Err(tr(
                    "cible : nom (lettres, chiffres, . _ -) ou adresse IPv4",
                    "target: name (letters, digits, . _ -) or IPv4 address",
                )
                .into());
            }
            if t.port_cible == 0 {
                return Err(tr("port cible : 1 à 65535", "target port: 1 to 65535").into());
            }
            (c, t.port_cible)
        }
        TunnelKind::Socks => (String::new(), 0),
    };
    // Local : `auth` sans objet, gardé à vrai (valeur sûre si le type change).
    let auth = t.auth || t.kind == TunnelKind::Local;
    Ok(TunnelSpec { id: t.id, nom, session, kind: t.kind, port_local: t.port_local, cible, port_cible, auth })
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct RawFile {
    version: u32,
    tunnels: Vec<serde_json::Value>,
}

/// Liste des tunnels.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tunnels {
    pub list: Vec<TunnelSpec>,
}

impl Tunnels {
    pub fn load(path: &Path) -> (Tunnels, Option<String>) {
        Self::from_loaded(appfile::load_json_tolerant::<RawFile>(path, MAX_APP_FILE_BYTES))
    }

    /// Relecture sans remplacer la mémoire (`appfile::peek_json`).
    pub fn peek(path: &Path) -> Result<Tunnels, String> {
        appfile::peek_json::<RawFile>(path, MAX_APP_FILE_BYTES).map(|l| Self::from_loaded(l).0)
    }

    fn from_loaded(l: appfile::Loaded<RawFile>) -> (Tunnels, Option<String>) {
        let mut warning = l.warning;
        let mut list: Vec<TunnelSpec> = Vec::new();
        let mut rejected = 0usize;
        for v in l.value.tunnels {
            match serde_json::from_value::<TunnelSpec>(v).ok().and_then(|t| validate(&t).ok()) {
                Some(t) if list.len() < MAX_TUNNELS && !list.iter().any(|x| x.id == t.id) => list.push(t),
                _ => rejected = rejected.saturating_add(1),
            }
        }
        if rejected > 0 && warning.is_none() {
            let fr = crate::display::fr_n(
                rejected,
                "tunnel invalide ou en surnombre ignoré",
                "tunnels invalides ou en surnombre ignorés",
            );
            warning = Some(tr_fmt!(
                "tunnels.json : {rejected} {fr}.",
                "tunnels.json: invalid or excess tunnels ignored: {rejected}."
            ));
        }
        (Tunnels { list }, warning)
    }

    pub fn get(&self, id: u64) -> Option<&TunnelSpec> {
        self.list.iter().find(|t| t.id == id)
    }

    pub fn upsert(&mut self, t: &TunnelSpec) -> Result<u64, String> {
        let mut t = validate(t)?;
        if let Some(slot) = self.list.iter_mut().find(|x| x.id == t.id && t.id != 0) {
            *slot = t.clone();
            return Ok(t.id);
        }
        if self.list.len() >= MAX_TUNNELS {
            return Err(tr_fmt!("{MAX_TUNNELS} tunnels au plus", "{MAX_TUNNELS} tunnels at most"));
        }
        t.id = self.list.iter().map(|x| x.id).max().unwrap_or(0).saturating_add(1);
        self.list.push(t.clone());
        Ok(t.id)
    }

    pub fn remove(&mut self, id: u64) {
        self.list.retain(|t| t.id != id);
    }

    pub fn to_json(&self) -> Vec<u8> {
        let v = serde_json::json!({ "version": 1, "tunnels": self.list });
        serde_json::to_vec_pretty(&v).unwrap_or_default()
    }

    pub fn save(&self, path: &Path, replacer: &dyn FileReplacer) -> io::Result<()> {
        appfile::write_atomic(path, &self.to_json(), replacer)
    }
}

/// Compteurs partagés d'un tunnel en marche.
#[derive(Debug, Default)]
pub struct TunnelStats {
    pub active: AtomicUsize,
    pub total: AtomicU64,
    pub refused: AtomicU64,
}

/// Tunnel en marche ; tout s'arrête à `stop()` ou à la destruction.
pub struct RunningTunnel {
    pub port: u16,
    pub stats: Arc<TunnelStats>,
    /// SOCKS authentifié (V3) : identifiants de CE démarrage (jamais écrits
    /// sur disque ni au journal ; effacés quand le tunnel et ses connexions
    /// sont détruits).
    pub credentials: Option<Arc<socks::SocksAuth>>,
    cancel: CancellationToken,
    done: tokio::sync::watch::Receiver<bool>,
}

impl RunningTunnel {
    pub fn stop(&self) {
        self.cancel.cancel();
    }

    pub fn is_stopped(&self) -> bool {
        *self.done.borrow()
    }

    /// V5 : tunnel FACTICE pour les tests d'état de l'interface (aucun port
    /// écouté, aucune connexion) ; compilé seulement pour les tests ou avec la
    /// feature `testutil` (jamais dans l'exe livré).
    #[cfg(any(test, feature = "testutil"))]
    #[doc(hidden)]
    pub fn fake(port: u16, credentials: Option<Arc<socks::SocksAuth>>, stopped: bool) -> RunningTunnel {
        let (_tx, done) = tokio::sync::watch::channel(stopped);
        RunningTunnel { port, stats: Arc::default(), credentials, cancel: CancellationToken::new(), done }
    }

    /// Récepteur signalant la fin du tunnel (arrêt ou connexion SSH fermée).
    pub fn watch_stopped(&self) -> tokio::sync::watch::Receiver<bool> {
        self.done.clone()
    }

    /// Attend la fin complète (accepteur et connexions).
    pub async fn stopped(&mut self) {
        while !*self.done.borrow() {
            if self.done.changed().await.is_err() {
                return;
            }
        }
    }
}

impl Drop for RunningTunnel {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// Démarre un tunnel sur `conn` (connexion déjà authentifiée).
pub async fn start(conn: Arc<Connection>, spec: &TunnelSpec) -> Result<RunningTunnel, String> {
    let spec = validate(spec)?;
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, spec.port_local));
    let listener = TcpListener::bind(addr).await.map_err(|e| {
        if e.kind() == io::ErrorKind::AddrInUse {
            tr_fmt!("port local {} déjà utilisé", "local port {} already in use", spec.port_local)
        } else {
            tr_fmt!(
                "écoute impossible sur 127.0.0.1:{} : {e}",
                "could not listen on 127.0.0.1:{}: {e}",
                spec.port_local
            )
        }
    })?;
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(spec.port_local);
    let credentials = if spec.kind == TunnelKind::Socks && spec.auth {
        Some(Arc::new(socks::SocksAuth::generate()?))
    } else {
        None
    };
    let creds_task = credentials.clone();
    let stats: Arc<TunnelStats> = Arc::default();
    let cancel = CancellationToken::new();
    let (done_tx, done) = tokio::sync::watch::channel(false);
    let (st, c2) = (Arc::clone(&stats), cancel.clone());
    tokio::spawn(async move {
        let mut tasks: JoinSet<()> = JoinSet::new();
        let mut conn_state = conn.state();
        loop {
            tokio::select! {
                biased;
                () = c2.cancelled() => break,
                r = conn_state.changed() => {
                    if r.is_err() || matches!(*conn_state.borrow(), ConnState::Disconnected(_)) {
                        break;
                    }
                }
                Some(_) = tasks.join_next(), if !tasks.is_empty() => {}
                a = listener.accept() => {
                    let Ok((sock, _)) = a else {
                        // 7.1.5 (audit S-12) : erreur durable (plus de descripteurs) : sans
                        // pause, la boucle occupait un cœur entier.
                        tokio::time::sleep(ACCEPT_RETRY).await;
                        continue;
                    };
                    if st.active.load(Ordering::SeqCst) >= MAX_TUNNEL_CONNECTIONS {
                        st.refused.fetch_add(1, Ordering::SeqCst);
                        drop(sock);
                        continue;
                    }
                    st.active.fetch_add(1, Ordering::SeqCst);
                    st.total.fetch_add(1, Ordering::SeqCst);
                    let (conn, spec, st2) = (Arc::clone(&conn), spec.clone(), Arc::clone(&st));
                    let auth = creds_task.clone();
                    tasks.spawn(async move {
                        let _ = serve(sock, &conn, &spec, auth.as_deref()).await;
                        st2.active.fetch_sub(1, Ordering::SeqCst);
                    });
                }
            }
        }
        // Arrêt : l'accepteur se ferme, toutes les connexions sont coupées.
        drop(listener);
        tasks.shutdown().await;
        drop(creds_task);
        st.active.store(0, Ordering::SeqCst);
        let _ = done_tx.send(true);
    });
    Ok(RunningTunnel { port, stats, credentials, cancel, done })
}

async fn serve(
    mut sock: TcpStream,
    conn: &Connection,
    spec: &TunnelSpec,
    auth: Option<&socks::SocksAuth>,
) -> Result<(), String> {
    let _ = sock.set_nodelay(true);
    let (host, port) = match spec.kind {
        TunnelKind::Local => (spec.cible.clone(), spec.port_cible),
        TunnelKind::Socks => {
            let t = tokio::time::timeout(SOCKS_HANDSHAKE_TIMEOUT, socks::handshake(&mut sock, auth))
                .await
                .map_err(|_| {
                tr("négociation SOCKS : délai dépassé", "SOCKS negotiation: timed out").to_owned()
            })??;
            (t.host(), t.port())
        }
    };
    let mut ch = match conn.direct_tcpip(&host, port).await {
        Ok(ch) => {
            if spec.kind == TunnelKind::Socks {
                socks::reply(&mut sock, socks::REP_OK).await.map_err(|e| e.to_string())?;
            }
            ch
        }
        Err(e) => {
            if spec.kind == TunnelKind::Socks {
                let _ = socks::reply(&mut sock, socks::REP_HOST_UNREACHABLE).await;
            }
            return Err(e.to_string());
        }
    };
    tokio::io::copy_bidirectional_with_sizes(&mut sock, &mut ch, TUNNEL_COPY_BUFFER, TUNNEL_COPY_BUFFER)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RenameReplacer;
    use crate::testutil::{Rng, TempDir};

    /// 7.1.5 (audit S-4) : illisible au démarrage seulement : jamais écrasé ensuite.
    #[test]
    fn v715_unreadable_file_is_never_overwritten() {
        let d = TempDir::new("tunnels-v715");
        let p = d.path().join("tunnels.json");
        let kept = b"contenu de l'utilisateur";
        let (v, w) = crate::testutil::unreadable_while(&p, kept, || Tunnels::load(&p)).unwrap();
        assert!(w.unwrap().contains("illisible"));
        assert!(v.save(&p, &RenameReplacer).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), kept);
    }

    fn local(nom: &str, port: u16) -> TunnelSpec {
        TunnelSpec {
            nom: nom.into(),
            session: "web".into(),
            kind: TunnelKind::Local,
            port_local: port,
            cible: "127.0.0.1".into(),
            port_cible: 5432,
            ..TunnelSpec::default()
        }
    }

    #[test]
    fn validation_and_file() {
        assert!(validate(&local("db", 15432)).is_ok());
        assert!(validate(&local("", 15432)).is_err());
        assert!(validate(&local("db", 0)).is_err());
        for bad in ["", "a b", "-x", "a;b", "a/b", "::1", "é"] {
            assert!(validate(&TunnelSpec { cible: bad.into(), ..local("t", 1) }).is_err(), "{bad}");
        }
        for ok in ["db.interne", "10.0.0.5", "srv_1-a"] {
            assert!(validate(&TunnelSpec { cible: ok.into(), ..local("t", 1) }).is_ok(), "{ok}");
        }
        assert!(validate(&TunnelSpec { port_cible: 0, ..local("t", 1) }).is_err());
        let s =
            validate(&TunnelSpec { kind: TunnelKind::Socks, cible: "ignorée".into(), ..local("s", 1080) })
                .unwrap();
        assert!(s.cible.is_empty());

        let d = TempDir::new("tunnels");
        let p = d.path().join("tunnels.json");
        let mut t = Tunnels::default();
        for i in 0..MAX_TUNNELS {
            t.upsert(&local(&format!("t{i}"), 20000 + u16::try_from(i).unwrap())).unwrap();
        }
        assert!(t.upsert(&local("trop", 1)).is_err());
        t.save(&p, &RenameReplacer).unwrap();
        assert_eq!(Tunnels::load(&p).0, t);
        std::fs::write(&p, r#"{"tunnels":[{"id":1,"nom":"a","session":"w","type":"local","port_local":1,"cible":"x y","port_cible":2},{"id":2,"nom":"b","session":"w","type":"remote","port_local":1}]}"#).unwrap();
        let (l, w) = Tunnels::load(&p);
        assert!(l.list.is_empty());
        assert!(w.unwrap().contains("2 tunnel"));
        // V3 : `auth` absent = vrai ; faux explicite conservé pour SOCKS ; Local toujours vrai.
        std::fs::write(&p, r#"{"tunnels":[{"id":1,"nom":"a","session":"w","type":"socks","port_local":1080},{"id":2,"nom":"b","session":"w","type":"socks","port_local":1081,"auth":false},{"id":3,"nom":"c","session":"w","type":"local","port_local":1,"cible":"x","port_cible":2,"auth":false}]}"#).unwrap();
        let (l, w) = Tunnels::load(&p);
        assert!(w.is_none());
        let auths: Vec<bool> = l.list.iter().map(|t| t.auth).collect();
        assert_eq!(auths, vec![true, false, true]);
        assert!(TunnelSpec::default().auth);
        let json = String::from_utf8(l.to_json()).unwrap();
        assert!(json.contains("\"auth\": false") && json.contains("\"auth\": true"));
        let mut rng = Rng::new(9);
        for _ in 0..50 {
            std::fs::write(&p, rng.texty(300, b"{}[]\":,tunnelsportlocalsocks")).unwrap();
            let _ = Tunnels::load(&p);
        }
    }
}
