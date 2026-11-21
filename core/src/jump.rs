//! ProxyJump (V2-F4) : analyse de la directive et résolution de la chaîne.
//!
//! - Liste séparée par des virgules de `[user@]hôte[:port]` (IPv6 entre
//!   crochets) ou d'alias de `ssh_config` ; ≤ `MAX_PROXY_JUMPS` sauts.
//! - Boucles refusées (même hôte:port deux fois, ou la cible parmi les sauts).
//! - Un saut qui a lui-même un ProxyJump/ProxyCommand est refusé (pas
//!   d'imbrication : option la plus simple et la plus sûre).

use crate::display::tr;
use crate::limits::MAX_PROXY_JUMPS;
use crate::ssh_config::{resolve, ResolveContext, Resolved};
use crate::tr_fmt;

/// Un saut tel qu'écrit dans `ProxyJump`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpSpec {
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
}

fn host_ok(h: &str) -> bool {
    !h.is_empty()
        && h.len() <= 255
        && !h.starts_with('-')
        && !h.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Analyse `ProxyJump` (`none` → aucun saut).
pub fn parse_proxy_jump(v: &str) -> Result<Vec<JumpSpec>, String> {
    let v = v.trim();
    if v.is_empty() || v.eq_ignore_ascii_case("none") {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for part in v.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err(tr("ProxyJump : saut vide", "ProxyJump: empty jump").into());
        }
        if part.starts_with("ssh://") {
            return Err(tr(
                "ProxyJump : forme ssh:// non prise en charge",
                "ProxyJump: ssh:// form not supported",
            )
            .into());
        }
        let (user, rest) = match part.rsplit_once('@') {
            Some((u, r)) if !u.is_empty() && !u.chars().any(|c| c.is_control() || c.is_whitespace()) => {
                (Some(u.to_owned()), r)
            }
            Some(_) => {
                return Err(tr_fmt!(
                    "ProxyJump : utilisateur invalide dans « {part} »",
                    "ProxyJump: invalid user in “{part}”"
                ))
            }
            None => (None, part),
        };
        let (host, port) = if let Some(r) = rest.strip_prefix('[') {
            let (h, after) = r.split_once(']').ok_or_else(|| {
                tr_fmt!(
                    "ProxyJump : crochet non fermé dans « {part} »",
                    "ProxyJump: unclosed bracket in “{part}”"
                )
            })?;
            let port = match after.strip_prefix(':') {
                Some(p) => Some(
                    p.parse::<u16>()
                        .ok()
                        .filter(|p| *p > 0)
                        .ok_or(tr("ProxyJump : port invalide", "ProxyJump: invalid port"))?,
                ),
                None if after.is_empty() => None,
                None => {
                    return Err(tr_fmt!("ProxyJump : « {part} » invalide", "ProxyJump: invalid “{part}”"))
                }
            };
            (h.to_owned(), port)
        } else {
            match rest.rsplit_once(':') {
                Some((h, p)) => (
                    h.to_owned(),
                    Some(
                        p.parse::<u16>()
                            .ok()
                            .filter(|p| *p > 0)
                            .ok_or(tr("ProxyJump : port invalide", "ProxyJump: invalid port"))?,
                    ),
                ),
                None => (rest.to_owned(), None),
            }
        };
        if !host_ok(&host) {
            return Err(tr_fmt!(
                "ProxyJump : hôte invalide dans « {part} »",
                "ProxyJump: invalid host in “{part}”"
            ));
        }
        out.push(JumpSpec { user, host, port });
        if out.len() > MAX_PROXY_JUMPS {
            return Err(tr_fmt!(
                "ProxyJump : {MAX_PROXY_JUMPS} sauts au plus",
                "ProxyJump: {MAX_PROXY_JUMPS} jumps at most"
            ));
        }
    }
    Ok(out)
}

/// Résout la cible et ses sauts. Erreur explicite pour : ProxyCommand,
/// trop de sauts, boucle, alias de saut invalide, ProxyJump imbriqué.
pub fn resolve_chain(rc: &ResolveContext, alias: &str) -> Result<(Resolved, Vec<Resolved>), String> {
    let target = resolve(rc, alias).map_err(|e| e.to_string())?;
    if target.proxy_command.is_some() {
        return Err(tr(
            "ProxyCommand non pris en charge : ouvrez la session dans Windows Terminal",
            "ProxyCommand not supported: open the session in Windows Terminal",
        )
        .into());
    }
    let Some(pj) = target.proxy_jump.clone() else { return Ok((target, Vec::new())) };
    let specs = parse_proxy_jump(&pj)?;
    let mut hops = Vec::new();
    let mut seen: Vec<(String, u16)> = vec![(target.host_name.to_lowercase(), target.port)];
    for s in specs {
        if s.host == alias {
            return Err(tr_fmt!(
                "ProxyJump : boucle (« {alias} » se désigne lui-même)",
                "ProxyJump: loop (“{alias}” refers to itself)"
            ));
        }
        let mut r = resolve(rc, &s.host)
            .map_err(|e| tr_fmt!("ProxyJump : saut « {} » : {e}", "ProxyJump: jump “{}”: {e}", s.host))?;
        if r.proxy_jump.is_some() || r.proxy_command.is_some() {
            return Err(tr_fmt!(
                "ProxyJump : le saut « {} » a lui-même un ProxyJump/ProxyCommand (imbrication non prise en charge)",
                "ProxyJump: jump “{}” itself has a ProxyJump/ProxyCommand (nesting not supported)",
                s.host
            ));
        }
        if let Some(u) = s.user {
            r.user = u;
        }
        if let Some(p) = s.port {
            r.port = p;
        }
        let key = (r.host_name.to_lowercase(), r.port);
        if seen.contains(&key) {
            return Err(tr_fmt!(
                "ProxyJump : boucle ({}:{} apparaît deux fois)",
                "ProxyJump: loop ({}:{} appears twice)",
                key.0,
                key.1
            ));
        }
        seen.push(key);
        hops.push(r);
    }
    Ok((target, hops))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    #[test]
    fn parsing() {
        assert!(parse_proxy_jump("none").unwrap().is_empty());
        let v = parse_proxy_jump("bastion, alice@b2:2222,[::1]:23,bob@[fe80::1]").unwrap();
        assert_eq!(v.len(), 4);
        assert_eq!(v[0], JumpSpec { user: None, host: "bastion".into(), port: None });
        assert_eq!(v[1], JumpSpec { user: Some("alice".into()), host: "b2".into(), port: Some(2222) });
        assert_eq!(v[2].host, "::1");
        assert_eq!(v[3].user.as_deref(), Some("bob"));
        for bad in
            ["a,,b", "a:0", "a:99999", "a:x", "-oProxyCommand=x", "[::1", "a b", "@h", "ssh://h", "a,b,c,d,e"]
        {
            assert!(parse_proxy_jump(bad).is_err(), "{bad}");
        }
    }

    fn ctx(d: &TempDir, config: &str) -> ResolveContext {
        let ssh = d.path().join("ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        std::fs::write(ssh.join("config"), config).unwrap();
        ResolveContext { ssh_dir: ssh, home_dir: d.path().to_path_buf(), local_user: "me".into() }
    }

    #[test]
    fn chains_loops_nesting_unknown() {
        let d = TempDir::new("jump");
        let rc = ctx(
            &d,
            "Host cible\n  HostName 10.0.0.5\n  ProxyJump b1,alice@b2:2022\n\
             Host b1\n  HostName 10.0.0.1\n  User ops\n\
             Host b2\n  HostName 10.0.0.2\n\
             Host boucle\n  HostName 10.0.0.9\n  ProxyJump b1,b1\n\
             Host soi\n  HostName 10.0.0.8\n  ProxyJump soi\n\
             Host imbrique\n  HostName 10.0.0.7\n  ProxyJump cible\n\
             Host retour\n  HostName 10.0.0.1\n  ProxyJump b1\n\
             Host cinq\n  ProxyJump a,b,c,d,e\n\
             Host cmd\n  ProxyCommand nc %h %p\n",
        );
        let (t, hops) = resolve_chain(&rc, "cible").unwrap();
        assert_eq!(t.host_name, "10.0.0.5");
        assert_eq!(hops.len(), 2);
        assert_eq!(
            (hops[0].host_name.as_str(), hops[0].user.as_str(), hops[0].port),
            ("10.0.0.1", "ops", 22)
        );
        assert_eq!(
            (hops[1].host_name.as_str(), hops[1].user.as_str(), hops[1].port),
            ("10.0.0.2", "alice", 2022)
        );
        assert!(resolve_chain(&rc, "boucle").unwrap_err().contains("boucle"));
        assert!(resolve_chain(&rc, "soi").unwrap_err().contains("boucle"));
        assert!(resolve_chain(&rc, "retour").unwrap_err().contains("boucle"), "cible = saut");
        assert!(resolve_chain(&rc, "imbrique").unwrap_err().contains("imbrication"));
        assert!(resolve_chain(&rc, "cinq").unwrap_err().contains("4 sauts"));
        assert!(resolve_chain(&rc, "cmd").unwrap_err().contains("ProxyCommand"));
        // Saut non déclaré : nom d'hôte brut (comme OpenSSH).
        let rc2 = ctx(&d, "Host x\n  HostName 10.1.1.1\n  ProxyJump inconnu.example\n");
        let (_, hops) = resolve_chain(&rc2, "x").unwrap();
        assert_eq!(hops[0].host_name, "inconnu.example");
        assert_eq!(hops[0].user, "me");
    }
}
