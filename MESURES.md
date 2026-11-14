# Mesures — SshClient

Machine de mesure : Windows 11 Pro 10.0.26300, x64. Rust 1.100.0 (MSVC).
Toutes les mesures utilisent le bac à sable `_sandbox` (supprimé à la fin).

## Étape B — spike (porte de décision)

Binaire : `cargo build --release --example spike` (release, LTO fat), fenêtre
Slint `backend-winit` + `renderer-software`, terminal alimenté par un
générateur synthétique, table `StandardTableView` de 20 000 lignes factices.

| Mesure | Résultat | Critère | Verdict |
|---|---|---|---|
| Taille de l'exe du spike | 11,1 Mo (11 072 512 o) | indicateur | — |
| Repos 35 s (1 terminal, contenu statique) | CPU 0,02 s cumulés, démarrage compris (≈ 0,06 %) ; 1 minuteur armé, 1 image | CPU ≈ 0, aucun minuteur répétitif | OK |
| Mémoire au repos | working set 43,4 Mo, privée 29,9 Mo | ≤ ~50 Mo privée | OK |
| Flux massif 81×43 (15 s) | 49,6 images/s, 149 Mo/s analysés, CPU 109 % d'un cœur (générateur compris) | ≥ 30 images/s | OK |
| Flux massif 183×112 (police 6 px, 10 s) | 46,7 images/s, 150 Mo/s, privée 47,9 Mo | ≥ 30 images/s, grille ≥ 200×60 en surface | OK |
| Stabilité : 3 × 10 Mo aléatoires + séquences invalides | aucune panique ni blocage ; 0,74 s par passe ; privée 33,2 → 32,6 → 34,7 Mo | pas de croissance | OK (bruit ± 2 Mo, pas de tendance) |
| Grilles 80×24, 132×43, 200×60 | rendu correct (test `sizes_80x24_to_200x60`), captures inspectées en clair et sombre | lisible et correcte | OK |

Notes :
- Le CPU « flux massif » inclut le thread générateur qui produit et analyse
  ~150 Mo/s en continu : en usage réel, le débit est limité par le réseau.
- Un garde OSC a été ajouté en amont du parseur VTE : avec la feature `std`,
  vte accumule une OSC sans limite (croissance mémoire possible sur un flux
  hostile). Le garde borne l'OSC à 1 Kio et jette les séquences plus longues.
- Seuls les glyphes absents de la police (idéogrammes CJK avec Cascadia Mono)
  sont dessinés comme un petit cadre ; aucune police de repli n'est chargée
  (une police CJK coûterait des dizaines de Mo de RAM).

Décision : le rendu terminal dans Slint (renderer logiciel) est **faisable** ;
on continue avec la pile imposée.
