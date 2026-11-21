//! Pastille de statut : test de joignabilité TCP de `HostName:Port`.
//!
//! - délai par hôte `STATUS_PROBE_TIMEOUT` (résolution DNS comprise) ;
//! - `STATUS_PROBE_PARALLEL` tests simultanés au plus ;
//! - `MAX_STATUS_HOSTS` hôtes au plus par série (au-delà : « non testé ») ;
//! - aucun octet n'est envoyé : simple ouverture puis fermeture TCP.

use std::time::Duration;

use futures_util::stream::{self, StreamExt};
use tokio::net::TcpStream;
use tokio_util::sync::CancellationToken;

use crate::limits::{MAX_STATUS_HOSTS, STATUS_PROBE_PARALLEL, STATUS_PROBE_TIMEOUT};

/// État d'une pastille.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Reach {
    /// Jamais testé, ou non testable (ProxyJump, ProxyCommand, au-delà de la borne).
    #[default]
    NotTested,
    InProgress,
    Reachable,
    Unreachable,
}

impl Reach {
    /// Code pour l'UI : 0 non testé, 1 en cours, 2 joignable, 3 injoignable.
    pub fn code(self) -> i32 {
        match self {
            Reach::NotTested => 0,
            Reach::InProgress => 1,
            Reach::Reachable => 2,
            Reach::Unreachable => 3,
        }
    }

    /// Libellé accessible (pas seulement la couleur), en paire FR/EN (V5.2).
    pub fn label(self) -> &'static str {
        use crate::display::tr;
        match self {
            Reach::NotTested => tr("non testé", "not tested"),
            Reach::InProgress => tr("test en cours", "testing"),
            Reach::Reachable => tr("joignable", "reachable"),
            Reach::Unreachable => tr("injoignable", "unreachable"),
        }
    }
}

/// Cible d'un test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    pub alias: String,
    /// `None` : non testable (ProxyJump…) → `NotTested`.
    pub addr: Option<(String, u16)>,
}

/// Teste une adresse : `Reachable` si la connexion TCP s'établit dans le délai.
pub async fn probe_one(host: &str, port: u16, timeout: Duration) -> Reach {
    if host.is_empty() || port == 0 || host.len() > 255 || host.chars().any(char::is_control) {
        return Reach::Unreachable;
    }
    match tokio::time::timeout(timeout, TcpStream::connect((host, port))).await {
        Ok(Ok(s)) => {
            drop(s);
            Reach::Reachable
        }
        _ => Reach::Unreachable,
    }
}

/// Teste une série ; `on_result` est appelé pour chaque hôte dès son résultat.
/// Bornée en nombre, parallélisme et durée ; annulable.
pub async fn probe_all(
    probes: Vec<Probe>,
    timeout: Duration,
    cancel: CancellationToken,
    mut on_result: impl FnMut(String, Reach),
) {
    let mut testable = Vec::new();
    for p in probes {
        match p.addr {
            Some(addr) if testable.len() < MAX_STATUS_HOSTS => testable.push((p.alias, addr)),
            _ => on_result(p.alias, Reach::NotTested),
        }
    }
    let mut results = stream::iter(testable)
        .map(|(alias, (host, port))| async move { (alias, probe_one(&host, port, timeout).await) })
        .buffer_unordered(STATUS_PROBE_PARALLEL);
    loop {
        tokio::select! {
            biased;
            () = cancel.cancelled() => return,
            r = results.next() => match r {
                Some((alias, reach)) => on_result(alias, reach),
                None => return,
            },
        }
    }
}

/// Série avec les délais par défaut.
pub async fn probe_all_default(
    probes: Vec<Probe>,
    cancel: CancellationToken,
    on_result: impl FnMut(String, Reach),
) {
    probe_all(probes, STATUS_PROBE_TIMEOUT, cancel, on_result).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use tokio::net::TcpListener;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn reachable_unreachable_not_tested_and_bounds() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = l.local_addr().unwrap().port();
        // Accepte et ferme aussitôt (la file d'attente ne sature pas).
        let acceptor = tokio::spawn(async move {
            while let Ok((s, _)) = l.accept().await {
                drop(s);
            }
        });
        // Port fermé : on libère un port tout juste réservé.
        let closed = {
            let t = TcpListener::bind("127.0.0.1:0").await.unwrap();
            t.local_addr().unwrap().port()
        };
        let mut probes = vec![
            Probe { alias: "ok".into(), addr: Some(("127.0.0.1".into(), open)) },
            Probe { alias: "ko".into(), addr: Some(("127.0.0.1".into(), closed)) },
            Probe { alias: "jump".into(), addr: None },
            Probe { alias: "ctl".into(), addr: Some(("a\nb".into(), 22)) },
        ];
        // Au-delà de la borne : non testé.
        for i in 0..MAX_STATUS_HOSTS {
            probes.push(Probe { alias: format!("x{i}"), addr: Some(("127.0.0.1".into(), open)) });
        }
        let mut got = std::collections::HashMap::new();
        let t0 = Instant::now();
        probe_all(probes, Duration::from_secs(3), CancellationToken::new(), |a, r| {
            got.insert(a, r);
        })
        .await;
        assert!(t0.elapsed() < Duration::from_secs(20));
        assert_eq!(got["ok"], Reach::Reachable);
        assert_eq!(got["ko"], Reach::Unreachable);
        assert_eq!(got["jump"], Reach::NotTested);
        assert_eq!(got["ctl"], Reach::Unreachable);
        assert_eq!(got.len(), MAX_STATUS_HOSTS + 4);
        let tested = got.values().filter(|r| **r != Reach::NotTested).count();
        assert_eq!(tested, MAX_STATUS_HOSTS);
        acceptor.abort();
    }

    #[tokio::test]
    async fn cancel_and_labels() {
        // Boucle locale uniquement : série annulée avant tout résultat.
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = l.local_addr().unwrap().port();
        assert_eq!(probe_one("", 22, Duration::from_secs(1)).await, Reach::Unreachable);
        assert_eq!(probe_one("127.0.0.1", 0, Duration::from_secs(1)).await, Reach::Unreachable);
        let c = CancellationToken::new();
        c.cancel();
        let mut n = 0;
        probe_all(
            vec![Probe { alias: "a".into(), addr: Some(("127.0.0.1".into(), open)) }],
            Duration::from_secs(3),
            c,
            |_, _| n += 1,
        )
        .await;
        assert_eq!(n, 0);
        assert_eq!(Reach::Reachable.label(), "joignable");
        assert_eq!(Reach::InProgress.code(), 1);
    }
}
