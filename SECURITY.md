# Politique de sécurité

## Versions suivies

Seule la dernière version publiée (onglet **Releases**) reçoit des correctifs.
L'archive Windows ARM64 (à partir de la 7.1.0) est expérimentale : même politique, mais
elle n'est testée que par l'intégration continue, jamais sur du matériel réel.

Pour vérifier qu'un téléchargement vient bien de ce dépôt (empreinte SHA-256 et
attestation de provenance, à partir de la 7.1.0) : voir le README, section
« Vérifier l'authenticité d'un téléchargement ».

## Ce que protègent DPAPI et Windows Hello (et ce qu'ils ne protègent pas)

Les passphrases enregistrées sont chiffrées par **DPAPI**, avec une clé dérivée de
votre session Windows. Windows Hello (ou le mot de passe Windows) verrouille
**l'interface de Sentier**, pas le chiffrement lui-même.

| Situation | Passphrases protégées ? |
|---|---|
| Le fichier `secrets.json` est copié sur un autre PC ou dans une sauvegarde | **Oui** : illisible sans votre session Windows |
| Un **autre compte** Windows du même PC | **Oui** : DPAPI est lié à votre compte |
| Quelqu'un devant Sentier **verrouillé** (manuellement ou par inactivité), votre compte Windows ayant un mot de passe | **Oui** : Hello ou mot de passe Windows exigé (depuis la 7.1.1, plus aucun contournement par « Ouvrir en mode verrouillé ») |
| Quelqu'un devant Sentier **verrouillé**, sur un compte Windows **sans mot de passe** | **Non** : Windows confirme que le compte n'a pas de mot de passe et « Déverrouiller » ouvre Sentier d'un clic (7.1.2) ; la session Windows ouverte permet déjà de lire le coffre DPAPI. Ajoutez un mot de passe Windows (puis Windows Hello si l'appareil le permet) : Réglages > Protection locale le rappelle |
| Un **programme malveillant lancé sous votre compte** (voleur d'informations…) | **Non** : il peut demander à DPAPI de déchiffrer, sans passer par Hello |
| Un **administrateur** du PC, ou quelqu'un qui connaît votre mot de passe Windows | **Non** : il peut récupérer les clés de DPAPI (outils publics) |

C'est une limite connue de DPAPI, commune à toutes les applications qui l'utilisent
(navigateurs compris). Conseils :
- gardez Windows à jour et n'exécutez pas de programme douteux sous votre compte ;
- pour les clés les plus sensibles, **n'enregistrez pas la passphrase** (case « Oublier
  la passphrase ») : elle sera demandée à chaque connexion et n'existera nulle part ;
- l'onglet **Protection locale** des Réglages rappelle cette limite.

Un coffre lié cryptographiquement à Windows Hello (puce TPM) est à l'étude pour une
version ultérieure ; rien n'est promis.

## Signaler une vulnérabilité

**N'ouvrez pas d'issue publique** pour une faille de sécurité.

Utilisez le signalement privé de GitHub : onglet **Security**, puis
**Report a vulnerability**. Le rapport n'est visible que du mainteneur.

Indiquez la version concernée et, si possible, comment reproduire le problème.
N'y joignez aucune donnée personnelle ni aucun secret (clé privée, mot de passe,
nom d'hôte réel, adresse IP) : utilisez des valeurs fictives.

Rappel : le mainteneur ne programme pas (voir [CONTRIBUTING.md](CONTRIBUTING.md)) ;
le délai de correction peut donc être long. Merci de laisser le temps de publier
un correctif avant toute divulgation.
