# Politique de sécurité

## Versions suivies

Seule la dernière version publiée (onglet **Releases**) reçoit des correctifs.
L'archive Windows ARM64 (à partir de la 7.1.0) est expérimentale : même politique, mais
elle n'est testée que par l'intégration continue, jamais sur du matériel réel.

Pour vérifier qu'un téléchargement vient bien de ce dépôt (empreinte SHA-256 et
attestation de provenance, à partir de la 7.1.0) : voir le README, section
« Vérifier l'authenticité d'un téléchargement ».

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
