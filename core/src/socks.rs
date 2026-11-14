//! SOCKS5 minimal (RFC 1928) pour les tunnels « SOCKS » (`-D`) :
//! sans authentification, commande CONNECT seule, adresses IPv4 ou nom de
//! domaine (IPv6 refusé), négociation ≤ `MAX_SOCKS_HANDSHAKE_BYTES` octets
//! (délai appliqué par l'appelant). Aucune résolution DNS locale : le nom est
//! transmis tel quel au serveur SSH.

use std::net::Ipv4Addr;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::limits::MAX_SOCKS_HANDSHAKE_BYTES;

/// Codes de réponse SOCKS5.
pub const REP_OK: u8 = 0x00;
pub const REP_FAILURE: u8 = 0x01;
pub const REP_HOST_UNREACHABLE: u8 = 0x04;
pub const REP_COMMAND_NOT_SUPPORTED: u8 = 0x07;
pub const REP_ADDRESS_NOT_SUPPORTED: u8 = 0x08;

/// Destination demandée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Ipv4(Ipv4Addr, u16),
    Domain(String, u16),
}

impl Target {
    pub fn host(&self) -> String {
        match self {
            Target::Ipv4(ip, _) => ip.to_string(),
            Target::Domain(d, _) => d.clone(),
        }
    }
    pub fn port(&self) -> u16 {
        match self {
            Target::Ipv4(_, p) | Target::Domain(_, p) => *p,
        }
    }
}

/// Lecteur à budget d'octets.
struct Budget<'a, S> {
    s: &'a mut S,
    left: usize,
}

impl<S: AsyncRead + Unpin> Budget<'_, S> {
    async fn exact(&mut self, buf: &mut [u8]) -> Result<(), String> {
        if buf.len() > self.left {
            return Err("négociation SOCKS trop longue".into());
        }
        self.left = self.left.saturating_sub(buf.len());
        self.s.read_exact(buf).await.map(|_| ()).map_err(|_| "négociation SOCKS interrompue".to_owned())
    }
    async fn byte(&mut self) -> Result<u8, String> {
        let mut b = [0u8; 1];
        self.exact(&mut b).await?;
        Ok(b[0])
    }
}

/// Réponse (adresse liée 0.0.0.0:0).
pub async fn reply<S: AsyncWrite + Unpin>(s: &mut S, code: u8) -> std::io::Result<()> {
    s.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
    s.flush().await
}

/// Négociation côté serveur : renvoie la destination ou une erreur (la
/// réponse d'erreur SOCKS adaptée a déjà été envoyée quand c'est possible).
pub async fn handshake<S: AsyncRead + AsyncWrite + Unpin>(s: &mut S) -> Result<Target, String> {
    let mut r = Budget { s, left: MAX_SOCKS_HANDSHAKE_BYTES };
    // Salut : VER, NMETHODS, METHODS.
    if r.byte().await? != 5 {
        return Err("version SOCKS non prise en charge (SOCKS5 seulement)".into());
    }
    let n = usize::from(r.byte().await?);
    if n == 0 {
        return Err("aucune méthode d'authentification proposée".into());
    }
    let mut methods = vec![0u8; n];
    r.exact(&mut methods).await?;
    if !methods.contains(&0) {
        let _ = r.s.write_all(&[5, 0xFF]).await;
        return Err("SOCKS : seule la méthode sans authentification est acceptée".into());
    }
    r.s.write_all(&[5, 0]).await.map_err(|e| e.to_string())?;
    // Requête : VER, CMD, RSV, ATYP.
    let mut head = [0u8; 4];
    r.exact(&mut head).await?;
    let [ver, cmd, _rsv, atyp] = head;
    if ver != 5 {
        let _ = reply(r.s, REP_FAILURE).await;
        return Err("requête SOCKS invalide".into());
    }
    let target = match atyp {
        1 => {
            let mut a = [0u8; 6];
            r.exact(&mut a).await?;
            let [a0, a1, a2, a3, p0, p1] = a;
            Target::Ipv4(Ipv4Addr::new(a0, a1, a2, a3), u16::from_be_bytes([p0, p1]))
        }
        3 => {
            let len = usize::from(r.byte().await?);
            let mut name = vec![0u8; len];
            r.exact(&mut name).await?;
            let mut p = [0u8; 2];
            r.exact(&mut p).await?;
            let ok = !name.is_empty()
                && name.iter().all(|c| c.is_ascii_alphanumeric() || b".-_".contains(c))
                && !name.starts_with(b"-");
            if !ok {
                let _ = reply(r.s, REP_ADDRESS_NOT_SUPPORTED).await;
                return Err("SOCKS : nom de domaine invalide".into());
            }
            Target::Domain(String::from_utf8_lossy(&name).into_owned(), u16::from_be_bytes(p))
        }
        4 => {
            let _ = reply(r.s, REP_ADDRESS_NOT_SUPPORTED).await;
            return Err("SOCKS : IPv6 non pris en charge".into());
        }
        _ => {
            let _ = reply(r.s, REP_ADDRESS_NOT_SUPPORTED).await;
            return Err("SOCKS : type d'adresse inconnu".into());
        }
    };
    if cmd != 1 {
        let _ = reply(r.s, REP_COMMAND_NOT_SUPPORTED).await;
        return Err("SOCKS : seule la commande CONNECT est acceptée".into());
    }
    if target.port() == 0 {
        let _ = reply(r.s, REP_FAILURE).await;
        return Err("SOCKS : port 0".into());
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::Rng;
    use std::time::Duration;

    async fn run(input: Vec<u8>) -> (Result<Target, String>, Vec<u8>) {
        let (mut client, mut server) = tokio::io::duplex(4096);
        let h = tokio::spawn(async move {
            let r = tokio::time::timeout(Duration::from_secs(2), handshake(&mut server)).await;
            r.unwrap_or_else(|_| Err("délai".into()))
        });
        client.write_all(&input).await.unwrap();
        // Fin d'écriture : une négociation tronquée échoue aussitôt.
        drop(client.shutdown().await);
        let r = h.await.unwrap();
        let mut out = Vec::new();
        let _ = tokio::time::timeout(Duration::from_millis(200), client.read_to_end(&mut out)).await;
        (r, out)
    }

    #[tokio::test]
    async fn valid_ipv4_and_domain() {
        let (r, out) = run(vec![5, 1, 0, 5, 1, 0, 1, 127, 0, 0, 1, 0x1F, 0x90]).await;
        assert_eq!(r, Ok(Target::Ipv4(Ipv4Addr::LOCALHOST, 8080)));
        assert_eq!(out, vec![5, 0]);
        let mut req = vec![5, 2, 2, 0, 5, 1, 0, 3, 11];
        req.extend_from_slice(b"example.org");
        req.extend_from_slice(&[0, 80]);
        let (r, _) = run(req).await;
        assert_eq!(r, Ok(Target::Domain("example.org".into(), 80)));
    }

    #[tokio::test]
    async fn refusals_with_proper_reply() {
        // Pas de méthode « sans authentification ».
        let (r, out) = run(vec![5, 1, 2]).await;
        assert!(r.is_err());
        assert_eq!(out, vec![5, 0xFF]);
        // BIND / UDP ASSOCIATE : commande non prise en charge.
        for cmd in [2u8, 3] {
            let (r, out) = run(vec![5, 1, 0, 5, cmd, 0, 1, 127, 0, 0, 1, 0, 80]).await;
            assert!(r.is_err());
            assert_eq!(out.get(2..4), Some(&[5u8, REP_COMMAND_NOT_SUPPORTED][..]));
        }
        // IPv6 refusé.
        let mut v6 = vec![5, 1, 0, 5, 1, 0, 4];
        v6.extend_from_slice(&[0; 18]);
        let (r, out) = run(v6).await;
        assert!(r.unwrap_err().contains("IPv6"));
        assert_eq!(out.get(3), Some(&REP_ADDRESS_NOT_SUPPORTED));
        // SOCKS4, domaine hostile, port 0.
        assert!(run(vec![4, 1, 0, 80, 127, 0, 0, 1, 0]).await.0.is_err());
        let mut bad = vec![5, 1, 0, 5, 1, 0, 3, 5];
        bad.extend_from_slice(b"a b;c");
        bad.extend_from_slice(&[0, 80]);
        assert!(run(bad).await.0.is_err());
        assert!(run(vec![5, 1, 0, 5, 1, 0, 1, 127, 0, 0, 1, 0, 0]).await.0.is_err());
        // Tronqué : erreur propre, jamais de blocage au-delà du délai.
        assert!(run(vec![5, 1]).await.0.is_err());
        assert!(run(vec![5, 1, 0, 5, 1, 0, 1, 127]).await.0.is_err());
    }

    #[tokio::test]
    async fn random_and_oversized_never_panic() {
        let mut rng = Rng::new(77);
        for i in 0..300 {
            let len = usize::try_from(rng.below(700)).unwrap();
            let mut v = rng.bytes(len);
            if i % 2 == 0 && v.len() > 2 {
                v[0] = 5;
            }
            let (r, _) = run(v).await;
            let _ = r;
        }
        // Budget : 600 octets maximum (255 méthodes + domaine de 255 = 519 légitimes).
        let mut big = vec![5, 255];
        big.extend(std::iter::repeat_n(0u8, 255));
        big.extend_from_slice(&[5, 1, 0, 3, 255]);
        big.extend(std::iter::repeat_n(b'a', 255));
        big.extend_from_slice(&[0, 80]);
        assert!(run(big).await.0.is_ok(), "519 octets légitimes acceptés");
    }
}
