# V5-ETAT — point de reprise (PROMPT-V5-COMPLET.md)

- Étape en cours : A [1/6] (préparation)
- Étapes terminées : aucune
- Prochaine action exacte : A.2 — vérifier le tag `v4-final` (existe, = 54f31b8), lancer fmt/clippy/`cargo test --locked` et `cargo test -p sshclient-platform --features dev-fake-auth`, noter les décomptes ici.
- Dernier commit : (voir `git log -1`) ; arbre : propre après ce commit (sauf `cargo-deny.txt`, fichier de l'utilisateur non suivi, laissé tel quel).
- Tests : non relancés.

## Base de l'étape A
- Toolchain : rustc 1.100.0, hôte x86_64-pc-windows-msvc `[testé]`.
- `sentier.ico` : 115 604 o, en-tête `00 00 01 00 07 00` `[testé]` ; `sentier-128.png` : PNG 128×128 RGBA `[testé]` (ignoré par `.gitignore` `*.png` : à forcer avec `git add -f` à l'étape F).
- Tag `v4-final` = 54f31b8 (V4 Étape K : clôture).

## Décisions prises
- `cargo-deny.txt` (sortie UTF-16 d'un `cargo deny` de l'utilisateur, non suivie) : ni commitée ni supprimée.

## Pièges rencontrés
- (aucun)

## Écarts à consigner (REPRISE.md section 4)
- (aucun)
