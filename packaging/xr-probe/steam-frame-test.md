# Horizon XR : essai Steam Frame (Linux ARM64)

Ce pack contient le prototype autonome OpenXR/Vulkan. Il inclut un monde de démo
et n'a pas besoin de Minecraft Java, d'un serveur ou d'un PC pour **jouer**.
Le transfert initial ci-dessous passe par le SteamOS Devkit Client sur un
ordinateur relié au même réseau. Ce n'est pas une installation Steam Store.
Ne pas choisir le mode Android ni Proton.

## Installer pour l'essai

1. Extraire l'archive et ouvrir le dossier `horizon-steam-frame`. Le fichier
   `BUILD.txt` identifie la révision testée ; `sha256sum -c SHA256SUMS.txt`
   vérifie les fichiers depuis un terminal Linux, si nécessaire.
2. Sur le casque, activer **Developer Mode**, puis ouvrir **Pair new host**.
   Sur l'ordinateur, enregistrer le casque dans **SteamOS Devkit Client**.
3. Dans **Title Upload** :
   - Nom : `Horizon XR Test`.
   - Dossier local : `horizon-steam-frame`.
   - Commande : `horizon-xr-mesh-arm64` (chemin relatif au dossier).
   - Runtime : **Steam Linux Runtime 3.0 ARM64 (Sniper)**.
4. Transférer, puis lancer depuis la bibliothèque du casque, rubrique
   **Non-Steam**. Une fois le transfert fini, le jeu tourne sur le casque.

[Procédure officielle Valve pour Steam Frame](https://partner.steamgames.com/doc/steamhardware/steamframe/loadgames)

## Parcours court (cinq minutes)

Toutes les commandes : [CONTROLS.md](../../CONTROLS.md). Dans l’archive, le fichier se trouve à côté de ce guide.

| Action | Résultat à observer |
| --- | --- |
| Lancer le jeu | Terrain visible dans les deux yeux, sans écran de chargement bloqué. |
| Joysticks gauche / droit | Déplacement puis rotation par crans ; le regard reste indépendant. |
| Viser à droite ; gâchettes droite / gauche | La droite casse et la gauche pose sur la face visée. |
| Croix directionnelle gauche, vers le bas | L'inventaire s'ouvre ; en visant un établi, c'est la grille 3×3. |
| Pointeur droit sur la barre de l'avant-bras gauche | Viser et valider une case avec la gâchette droite ne casse pas le décor. |
| Bouton View à gauche | Pause sans déplacement ni édition ; le panneau indique View pour reprendre. |
| Reprendre, puis quitter et relancer | Vérifier qu'une modification de terrain et le bloc sélectionné sont conservés. |

A / B à droite : changer de case occupée / changer de terrain. Pour une
première mesure, marcher dix secondes, puis lire FPS et P95 dans Pause.
Cela mesure les images soumises par le **jeu**, pas le taux de rafraîchissement
du casque. Le test court ne remplace pas un essai prolongé.

En cas d'écart : noter la révision dans `BUILD.txt`, la version de SteamOS
et SteamVR, l'étape et ce qui se passe. Une capture utile est suffisante ;
ne pas partager de mot de passe, d'adresse IP privée ni de journal complet.
Les données de la démo sont distinctes des sauvegardes Horizon habituelles.

Les contrôles natifs utilisent le [profil OpenXR Steam Frame de Valve](https://partner.steamgames.com/doc/steamhardware/steamframe/input).
Ce pack ne certifie pas la compatibilité matérielle : ce parcours sert à la vérifier.
