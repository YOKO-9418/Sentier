//! SOCKS5 minimal (RFC 1928) pour les tunnels « SOCKS » (`-D`) :
//! authentification nom d'utilisateur/mot de passe (RFC 1929, méthode 0x02)
//! par défaut (V3), sinon sans authentification si l'utilisateur l'a choisi ;
//! commande CONNECT seule, adresses IPv4 ou nom de domaine (IPv6 refusé),
//! négociation ≤ `MAX_SOCKS_HANDSHAKE_BYTES` octets (délai appliqué par
//! l'appelant). Aucune résolution DNS locale : le nom est transmis tel quel
//! au serveur SSH.

use std::net::Ipv4Addr;

use subtle::ConstantTimeEq;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use zeroize::Zeroizing;

use crate::display::tr;
use crate::limits::{MAX_SOCKS_AUTH_FAILURES, MAX_SOCKS_HANDSHAKE_BYTES, SOCKS_PASS_CHARS, SOCKS_USER_CHARS};
use crate::secret::SecretString;
use crate::tr_fmt;

/// Identifiants SOCKS5 d'un tunnel en marche (V3) : aléatoires à chaque
/// démarrage, jamais écrits sur disque ni au journal, effacés à la
/// destruction (`SecretString`), `Debug` masqué, pas de `Clone`.
pub struct SocksAuth {
    user: SecretString,
    pass: SecretString,
}

impl std::fmt::Debug for SocksAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SocksAuth(***)")
    }
}

const ALNUM: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// `n` caractères alphanumériques uniformes (aléa système, rejet des octets ≥ 248).
fn random_alnum(n: usize) -> Result<SecretString, String> {
    let mut out = Zeroizing::new(String::with_capacity(n));
    let mut buf = Zeroizing::new([0u8; 64]);
    while out.len() < n {
        getrandom::fill(buf.as_mut())
            .map_err(|_| tr("aléa système indisponible", "system randomness unavailable").to_owned())?;
        for b in buf.iter() {
            if out.len() >= n {
                break;
            }
            // 248 = 4 × 62 : pas de biais modulo.
            if *b < 248 {
                if let Some(c) = ALNUM.get(usize::from(*b % 62)) {
                    out.push(char::from(*c));
                }
            }
        }
    }
    Ok(SecretString::from_str_copy(&out))
}

impl SocksAuth {
    /// Nouveaux identifiants : 16 et 24 caractères alphanumériques.
    pub fn generate() -> Result<SocksAuth, String> {
        Ok(SocksAuth { user: random_alnum(SOCKS_USER_CHARS)?, pass: random_alnum(SOCKS_PASS_CHARS)? })
    }

    pub fn user(&self) -> &str {
        self.user.expose()
    }

    pub fn pass(&self) -> &str {
        self.pass.expose()
    }

    /// Comparaison en temps constant (les DEUX champs toujours comparés ;
    /// seule la longueur, fixe et publique, peut court-circuiter).
    fn matches(&self, user: &[u8], pass: &[u8]) -> bool {
        let u = self.user.expose().as_bytes().ct_eq(user);
        let p = self.pass.expose().as_bytes().ct_eq(pass);
        bool::from(u & p)
    }
}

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
            return Err(tr("négociation SOCKS trop longue", "SOCKS negotiation too long").into());
        }
        self.left = self.left.saturating_sub(buf.len());
        self.s
            .read_exact(buf)
            .await
            .map(|_| ())
            .map_err(|_| tr("négociation SOCKS interrompue", "SOCKS negotiation interrupted").to_owned())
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

/// Méthodes SOCKS5 (RFC 1928).
const METHOD_NONE: u8 = 0x00;
const METHOD_USER_PASS: u8 = 0x02;
const METHOD_REFUSED: u8 = 0xFF;

/// Sous-négociation RFC 1929 : jusqu'à `MAX_SOCKS_AUTH_FAILURES` essais, puis
/// fermeture. Les champs lus sont effacés à la destruction ; aucun n'apparaît
/// dans un message d'erreur.
async fn authenticate<S: AsyncRead + AsyncWrite + Unpin>(
    r: &mut Budget<'_, S>,
    auth: &SocksAuth,
) -> Result<(), String> {
    let mut failures = 0u32;
    loop {
        if r.byte().await? != 1 {
            let _ = r.s.write_all(&[1, 0xFF]).await;
            return Err(tr(
                "SOCKS : version d'authentification invalide",
                "SOCKS: invalid authentication version",
            )
            .into());
        }
        let ulen = usize::from(r.byte().await?);
        let mut user = Zeroizing::new(vec![0u8; ulen]);
        r.exact(&mut user).await?;
        let plen = usize::from(r.byte().await?);
        let mut pass = Zeroizing::new(vec![0u8; plen]);
        r.exact(&mut pass).await?;
        if auth.matches(&user, &pass) {
            r.s.write_all(&[1, 0]).await.map_err(|e| e.to_string())?;
            return Ok(());
        }
        failures = failures.saturating_add(1);
        let _ = r.s.write_all(&[1, 1]).await;
        if failures >= MAX_SOCKS_AUTH_FAILURES {
            return Err(tr_fmt!(
                "SOCKS : identifiants refusés ({failures} échecs)",
                "SOCKS: credentials rejected ({failures} failures)"
            ));
        }
    }
}

/// Négociation côté serveur : renvoie la destination ou une erreur (la
/// réponse d'erreur SOCKS adaptée a déjà été envoyée quand c'est possible).
/// `auth` = `Some` : seule la méthode 0x02 (RFC 1929) est acceptée ; `None` :
/// seule la méthode sans authentification (choix explicite de l'utilisateur).
pub async fn handshake<S: AsyncRead + AsyncWrite + Unpin>(
    s: &mut S,
    auth: Option<&SocksAuth>,
) -> Result<Target, String> {
    let mut r = Budget { s, left: MAX_SOCKS_HANDSHAKE_BYTES };
    // Salut : VER, NMETHODS, METHODS.
    if r.byte().await? != 5 {
        return Err(tr(
            "version SOCKS non prise en charge (SOCKS5 seulement)",
            "SOCKS version not supported (SOCKS5 only)",
        )
        .into());
    }
    let n = usize::from(r.byte().await?);
    if n == 0 {
        return Err(
            tr("aucune méthode d'authentification proposée", "no authentication method offered").into()
        );
    }
    let mut methods = vec![0u8; n];
    r.exact(&mut methods).await?;
    let wanted = if auth.is_some() { METHOD_USER_PASS } else { METHOD_NONE };
    if !methods.contains(&wanted) {
        let _ = r.s.write_all(&[5, METHOD_REFUSED]).await;
        return Err(if auth.is_some() {
            tr(
                "SOCKS : authentification nom d'utilisateur/mot de passe exigée",
                "SOCKS: username/password authentication required",
            )
            .into()
        } else {
            tr(
                "SOCKS : seule la méthode sans authentification est acceptée",
                "SOCKS: only the no-authentication method is accepted",
            )
            .into()
        });
    }
    r.s.write_all(&[5, wanted]).await.map_err(|e| e.to_string())?;
    if let Some(a) = auth {
        authenticate(&mut r, a).await?;
    }
    // Requête : VER, CMD, RSV, ATYP.
    let mut head = [0u8; 4];
    r.exact(&mut head).await?;
    let [ver, cmd, _rsv, atyp] = head;
    if ver != 5 {
        let _ = reply(r.s, REP_FAILURE).await;
        return Err(tr("requête SOCKS invalide", "invalid SOCKS request").into());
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
                return Err(tr("SOCKS : nom de domaine invalide", "SOCKS: invalid domain name").into());
            }
            Target::Domain(String::from_utf8_lossy(&name).into_owned(), u16::from_be_bytes(p))
        }
        4 => {
            let _ = reply(r.s, REP_ADDRESS_NOT_SUPPORTED).await;
            return Err(tr("SOCKS : IPv6 non pris en charge", "SOCKS: IPv6 not supported").into());
        }
        _ => {
            let _ = reply(r.s, REP_ADDRESS_NOT_SUPPORTED).await;
            return Err(tr("SOCKS : type d'adresse inconnu", "SOCKS: unknown address type").into());
        }
    };
    if cmd != 1 {
        let _ = reply(r.s, REP_COMMAND_NOT_SUPPORTED).await;
        return Err(tr(
            "SOCKS : seule la commande CONNECT est acceptée",
            "SOCKS: only the CONNECT command is accepted",
        )
        .into());
    }
    if target.port() == 0 {
        let _ = reply(r.s, REP_FAILURE).await;
        return Err(tr("SOCKS : port 0", "SOCKS: port 0").into());
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::Rng;
    use std::sync::Arc;
    use std::time::Duration;

    async fn run(input: Vec<u8>) -> (Result<Target, String>, Vec<u8>) {
        run_with(input, None).await
    }

    async fn run_with(input: Vec<u8>, auth: Option<Arc<SocksAuth>>) -> (Result<Target, String>, Vec<u8>) {
        let (mut client, mut server) = tokio::io::duplex(8192);
        let h = tokio::spawn(async move {
            let r =
                tokio::time::timeout(Duration::from_secs(2), handshake(&mut server, auth.as_deref())).await;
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
        // Budget (255 méthodes + domaine de 255 = 519 légitimes sans authentification).
        let mut big = vec![5, 255];
        big.extend(std::iter::repeat_n(0u8, 255));
        big.extend_from_slice(&[5, 1, 0, 3, 255]);
        big.extend(std::iter::repeat_n(b'a', 255));
        big.extend_from_slice(&[0, 80]);
        assert!(run(big).await.0.is_ok(), "519 octets légitimes acceptés");
    }

    /// Essai RFC 1929 : VER=1, ULEN, UNAME, PLEN, PASSWD.
    fn attempt(user: &[u8], pass: &[u8]) -> Vec<u8> {
        let mut v = vec![1, u8::try_from(user.len()).unwrap()];
        v.extend_from_slice(user);
        v.push(u8::try_from(pass.len()).unwrap());
        v.extend_from_slice(pass);
        v
    }

    const CONNECT_8080: [u8; 10] = [5, 1, 0, 1, 127, 0, 0, 1, 0x1F, 0x90];

    #[test]
    fn generated_credentials() {
        let a = SocksAuth::generate().unwrap();
        let b = SocksAuth::generate().unwrap();
        assert_eq!((a.user().len(), a.pass().len()), (16, 24));
        assert!(a.user().bytes().chain(a.pass().bytes()).all(|c| c.is_ascii_alphanumeric()));
        assert_ne!(a.user(), b.user(), "aléatoires à chaque démarrage");
        assert_ne!(a.pass(), b.pass());
        let dbg = format!("{a:?}");
        assert!(!dbg.contains(a.user()) && !dbg.contains(a.pass()), "{dbg}");
        assert!(a.matches(a.user().as_bytes(), a.pass().as_bytes()));
        assert!(!a.matches(a.user().as_bytes(), b.pass().as_bytes()));
        assert!(!a.matches(b.user().as_bytes(), a.pass().as_bytes()));
        assert!(!a.matches(b"", b""));
        // Préfixe / suffixe : refusés (longueur différente).
        let short = a.pass().get(..23).unwrap().as_bytes().to_vec();
        assert!(!a.matches(a.user().as_bytes(), &short));
        let mut long = a.pass().as_bytes().to_vec();
        long.push(b'x');
        assert!(!a.matches(a.user().as_bytes(), &long));
    }

    #[tokio::test]
    async fn rfc1929_good_bad_and_no_auth_refused() {
        let a = Arc::new(SocksAuth::generate().unwrap());
        let (u, p) = (a.user().as_bytes().to_vec(), a.pass().as_bytes().to_vec());

        // Bons identifiants : méthode 0x02 choisie, succès, puis CONNECT.
        let mut input = vec![5, 2, 0, 2];
        input.extend(attempt(&u, &p));
        input.extend_from_slice(&CONNECT_8080);
        let (r, out) = run_with(input, Some(Arc::clone(&a))).await;
        assert_eq!(r, Ok(Target::Ipv4(Ipv4Addr::LOCALHOST, 8080)));
        assert_eq!(out, vec![5, 2, 1, 0]);

        // Méthode « sans authentification » seule : refusée quand auth est exigée.
        let (r, out) = run_with(vec![5, 1, 0, 5, 1, 0, 1, 127, 0, 0, 1, 0, 80], Some(Arc::clone(&a))).await;
        assert!(r.unwrap_err().contains("exigée"));
        assert_eq!(out, vec![5, 0xFF]);
        // Et la méthode 0x02 n'est pas acceptée par un tunnel sans authentification.
        let (r, out) = run_with(vec![5, 1, 2], None).await;
        assert!(r.is_err());
        assert_eq!(out, vec![5, 0xFF]);

        // Un échec puis succès sur la même connexion.
        let mut input = vec![5, 1, 2];
        input.extend(attempt(&u, b"mauvais"));
        input.extend(attempt(&u, &p));
        input.extend_from_slice(&CONNECT_8080);
        let (r, out) = run_with(input, Some(Arc::clone(&a))).await;
        assert!(r.is_ok());
        assert_eq!(out, vec![5, 2, 1, 1, 1, 0]);

        // 3 échecs : fermeture, CONNECT jamais lu ; message sans identifiant.
        let mut input = vec![5, 1, 2];
        for bad in [&b"x"[..], &p[..23], b""] {
            input.extend(attempt(&u, bad));
        }
        input.extend(attempt(&u, &p));
        input.extend_from_slice(&CONNECT_8080);
        let (r, out) = run_with(input, Some(Arc::clone(&a))).await;
        let e = r.unwrap_err();
        assert!(e.contains("3 échecs"), "{e}");
        assert!(!e.contains(a.user()) && !e.contains(a.pass()));
        assert_eq!(out, vec![5, 2, 1, 1, 1, 1, 1, 1]);
        // Nom d'utilisateur faux, mot de passe juste : refusé.
        let mut input = vec![5, 1, 2];
        input.extend(attempt(b"admin", &p));
        let (r, _) = run_with(input, Some(Arc::clone(&a))).await;
        assert!(r.is_err());
    }

    #[tokio::test]
    async fn rfc1929_hostile_bytes() {
        let a = Arc::new(SocksAuth::generate().unwrap());
        let (u, p) = (a.user().as_bytes().to_vec(), a.pass().as_bytes().to_vec());
        // Version de sous-négociation invalide, tronqué à chaque position.
        let (r, out) = run_with(vec![5, 1, 2, 9, 1, b'a', 1, b'b'], Some(Arc::clone(&a))).await;
        assert!(r.is_err());
        assert_eq!(out, vec![5, 2, 1, 0xFF]);
        let full = {
            let mut v = vec![5, 1, 2];
            v.extend(attempt(&u, &p));
            v
        };
        for n in 3..full.len() {
            let (r, _) = run_with(full[..n].to_vec(), Some(Arc::clone(&a))).await;
            assert!(r.is_err(), "tronqué à {n}");
        }
        // Champs de 255 octets ×3 (taille maximale), puis bons identifiants : dans le budget.
        let mut big = vec![5, 255];
        big.extend(std::iter::repeat_n(2u8, 255));
        for _ in 0..2 {
            big.extend(attempt(&[b'u'; 255], &[0xFF; 255]));
        }
        big.extend(attempt(&u, &p));
        big.extend_from_slice(&[5, 1, 0, 3, 255]);
        big.extend(std::iter::repeat_n(b'a', 255));
        big.extend_from_slice(&[0, 80]);
        assert!(run_with(big, Some(Arc::clone(&a))).await.0.is_ok());
        // Au-delà du budget : refus propre.
        let mut over = vec![5, 255];
        over.extend(std::iter::repeat_n(2u8, 255));
        for _ in 0..3 {
            over.extend(attempt(&[b'u'; 255], &[0xFF; 255]));
        }
        assert!(run_with(over, Some(Arc::clone(&a))).await.0.is_err());
        // Octets aléatoires derrière la méthode 0x02 : jamais de panique.
        let mut rng = Rng::new(1929);
        for _ in 0..300 {
            let mut v = vec![5, 1, 2];
            let len = usize::try_from(rng.below(800)).unwrap();
            v.extend(rng.bytes(len));
            let _ = run_with(v, Some(Arc::clone(&a))).await;
        }
    }
}
