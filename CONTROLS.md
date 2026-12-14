# Commandes de Horizon XR

Ce guide couvre le **prototype autonome jouable** : téléphone Android, Meta Quest 3, PICO 4 et Steam Frame sous Linux ARM64. Les commandes décrivent ce qui est implémenté, pas une certification matérielle. Quest 3 et le mode téléphone ont été utilisés pendant le développement ; les profils PICO 4 et Steam Frame restent à essayer sur leurs appareils. Le client PC Horizon classique a ses propres réglages et n’est pas couvert ici.

## Premier lancement du mode Solo

Sur un casque Android, prépare le jeu dans le panneau, puis sélectionne **Entrer en VR** avec le pointeur du casque. Sur téléphone, le jeu passe directement en 3D après préparation, sans ce bouton. Steam Frame ne passe pas par cet écran Android. La version Solo de test n’utilise pas le fichier du sac de la démo : son inventaire ne se gère pas comme celui décrit dans le tableau ci-dessous.

## Jouer dans le monde

| Action | Téléphone Android (paysage) | Meta Quest 3 | PICO 4 | Steam Frame (profil natif) |
| --- | --- | --- | --- | --- |
| Avancer, reculer, se déplacer de côté | Pose puis fais glisser le pouce dans la moitié gauche ; le joystick apparaît au point de départ. | Stick gauche | Stick gauche | Stick gauche |
| Tourner et regarder | Fais glisser dans la moitié droite. | Stick droit par crans ; tête libre | Stick droit par crans ; tête libre | Stick droit par crans ; tête libre |
| Viser un bloc ou un établi | Viseur au centre de l’écran ; oriente la caméra avec le stick droit. | Pointe avec la manette droite. | Pointe avec la manette droite. | Pointe avec la manette droite. |
| Casser le bloc visé | **−** en bas à droite. | Gâchette droite | Gâchette droite | Gâchette droite |
| Poser le bloc sélectionné | **+** en bas à droite. | Gâchette gauche | Gâchette gauche | Gâchette gauche |
| Choisir une case rapide | Touche l’une des 9 cases en bas à gauche. | Lève l’avant-bras gauche, vise une case avec la droite et presse la gâchette droite. | Même geste côté manettes. | Même geste côté manettes. |
| Passer à la prochaine case occupée | Pas de raccourci séparé ; touche la case voulue. | **A** à droite | **A** à droite | **A** à droite |
| Ouvrir ou fermer l’inventaire | Icône **grille** en haut au centre pour ouvrir ; **×** du panneau pour fermer. | **X** à gauche, ou **×** du panneau pour fermer. | **X** à gauche, ou **×** du panneau pour fermer. | **Bas** sur la croix gauche, ou **×** du panneau pour fermer. |
| Ouvrir l’établi 3×3 | Vise un établi posé, puis touche le bouton **Établi**. | Vise l’établi puis presse **X** à gauche. | Vise l’établi puis presse **X** à gauche. | Vise l’établi puis presse **Bas** sur la croix gauche. |
| Changer de terrain entre la scène de départ et la démo générée | Bouton **montagne** en haut à droite, à gauche de Pause. | **B** à droite | **B** à droite | **B** à droite |
| Recentrer | Bouton **maison** en haut à gauche. | Recentrage du casque via le système. | Recentrage du casque via le système. | Recentrage du casque via le système. |
| Mettre en pause / reprendre | Bouton **⏸** tout en haut à droite ; touche la carte Pause pour reprendre. | **Y** à gauche, puis **Y** pour reprendre. | **Y** à gauche, puis **Y** pour reprendre. | **View** à gauche, puis **View** pour reprendre. |
| Lire les mesures de fluidité | Déplace-toi une dizaine de secondes dans la même scène, puis ouvre Pause. | Même procédure | Même procédure | Même procédure |

- Les joysticks tactiles ne s’affichent pas dans un casque. Sur téléphone, tu peux garder le pouce gauche appuyé pour marcher, lever le pouce droit puis toucher **+** ou **−**.
- En VR, le rayon de droite sert aussi à viser pour la gâchette gauche. Écarte-le de la barre sur le bras avant de poser ou de casser dans le monde. Avec l’inventaire ou la pause ouverts, les actions de jeu ne passent pas derrière le panneau.
- Le profil Steam Frame natif n’est utilisé que si le runtime OpenXR le propose et accepte ses raccourcis. Sinon, le runtime peut remapper un profil compatible ; le tableau décrit le profil natif, pas les remappages personnalisés. Certaines commandes optionnelles dépendent aussi du profil exposé par le runtime des autres casques.
- Le mode Pause affiche la cadence du jeu (FPS) et le P95 de l’intervalle entre images soumises. Ce n’est ni le taux de rafraîchissement de l’écran ni une mesure du GPU.

## Inventaire, clavier et fabrication

Sur téléphone, **valider** signifie toucher l’élément. Sur les trois casques, **valider** signifie viser l’élément avec le rayon de la manette droite et presser la gâchette droite.

| Action | Téléphone Android | Quest 3, PICO 4 et Steam Frame |
| --- | --- | --- |
| Parcourir le catalogue | Touche **Blocs**. | Valide **Blocs**. |
| Chercher un objet | Touche **Rech**, puis le champ. Utilise le clavier du panneau, la touche d’effacement ou **>** pour le masquer. | Valide les mêmes éléments au rayon. |
| Gérer le stockage et ouvrir le craft personnel | Touche **Sac** : stockage, barre rapide et grille personnelle 2×2. | Valide **Sac** sur le panneau de l’avant-bras. |
| Prendre ou copier un objet, le déplacer ou le ranger | Touche la source puis la destination ; tu peux aussi glisser entre cases compatibles. | Valide la source, puis la destination avec un second appui. Pas de glisser-déposer avec la gâchette maintenue. |
| Jeter l’objet tenu | Dans **Sac**, touche la case poubelle. | Dans **Sac**, vise et valide la case poubelle. |
| Répartir les ingrédients | Prends une pile puis touche chaque case de la grille pour y déposer un ingrédient. | Prends une pile puis valide chaque case de la grille une fois. |
| Récupérer le résultat du craft | Libère le curseur, touche la case résultat, puis une case de stockage ou de la barre. | Libère le curseur, valide le résultat puis la case de destination. |
| Quitter l’inventaire ou l’établi | **×** dans le panneau. | Bouton d’inventaire du casque ou **×** dans le panneau. |

### Recettes et pose

- **Sac 2×2** ou **établi 3×3** : une bûche de chêne seule donne quatre planches ; quatre planches en carré 2×2 donnent un établi.
- **Établi 3×3** : trois pierres ordinaires ou trois planches de chêne alignées sur une seule rangée donnent six dalles du même matériau. Laisse les autres cases vides.
- **Bûche** : vise le dessus ou le dessous pour une bûche verticale, un côté pour une bûche horizontale. Le contour de la face indique l’orientation avant la pose.
- **Dalle** : vise le dessus d’un bloc pour poser une dalle basse, le dessous pour une dalle haute. Vise la face qui donne sur la moitié vide d’une dalle du même type pour les réunir en un seul bloc. Sur le côté, la nouvelle dalle se pose à côté.
- La pose est en mode créatif : elle ne consomme pas la pile sélectionnée. L’inventaire et les modifications des mondes éditables se sauvegardent automatiquement. Les cartes importées en aperçu restent en lecture seule.

## Ouvrir une carte d’aperçu

- **Android téléphone, Quest 3, PICO 4** : ouvre un ZIP d’aperçu Horizon avec l’application lorsque le système la propose comme destination. Voir [le format et les exemples d’import](packaging/xr-probe/README.md).
- **Steam Frame** : l’aperçu Linux accepte un dossier préparé via `HORIZON_XR_PREVIEW`. Voir [le guide du prototype et les exemples](packaging/xr-probe/README.md) et [le guide de test Steam Frame](packaging/xr-probe/steam-frame-test.md).

## Jouer dans une copie Anvil éditable

- **Android téléphone, Quest 3, PICO 4** : ouvre avec Horizon XR le ZIP spécial fourni pour l’essai. Il crée une copie privée. Ferme complètement l’application puis relance-la depuis son icône pour reprendre cette copie. L’emplacement expérimental est unique : partager à nouveau ce ZIP ou un autre ZIP éditable ne remplace jamais la copie.
- **Steam Frame** : prépare une copie avec `--copy-preview-world`, puis démarre avec `HORIZON_XR_EDITABLE_COPY` pointant sur son dossier. Ne combine pas ce réglage avec `HORIZON_XR_PREVIEW`.
- **Sur tous les supports** : sélectionne **Pierre** dans la barre ou le catalogue, vise un sol dégagé à distance du joueur et utilise **Poser**. Vise la pierre posée et utilise **Casser**. Seule la pierre ordinaire peut être posée ou cassée dans cette copie ; les gestes sont ceux du tableau. Les ZIP ordinaires restent en lecture seule et la source n’est pas modifiée.
- Ce parcours est expérimental. La compilation ne remplace pas un essai d’import et de reprise sur chaque appareil.

## Essai développeur avec le vrai moteur solo

Cet essai distinct n'est pas la démo ci-dessus. Il utilise un petit monde
local et sa sauvegarde privée. Sur téléphone, **↑** au-dessus de **−** fait sauter lorsque le personnage est au sol. En VR, **A** sur la manette droite fait sauter dans ce mode Solo (Quest, PICO et Steam Frame avec un profil prenant en charge A, à valider sur matériel). **+ / −** sur téléphone et les gâchettes
gauche / droite en VR envoient la pose / casse au serveur. Le rayon bleu de la manette droite montre la direction visée. En survie, garde **−** ou la **gâchette droite** enfoncée en visant le même bloc pour miner ; relâcher avant la fin annule. Pour poser, utilise un bloc de ta barre rapide. Si la main est vide, la commande de pose sélectionne le premier bloc réellement présent dans la barre ; elle n’en crée pas. Les joysticks gardent la visée et les déplacements habituels. Le sac, la barre rapide, le
changement de terrain et les commandes de recentrage de la démo ne
s'appliquent pas à cet essai. La pause suspend la saisie, pas la simulation
du serveur. Le démarrage de la 0.30.9 a été confirmé sur téléphone et Quest ; les modifications de déplacement et de terrain nécessitent un nouvel essai.
Voir [le guide de l'essai](packaging/xr-solo/README.md).

Pour modifier une commande, mets à jour ce fichier dans le même changement, y compris si seul le geste, le bouton d’un casque ou le comportement selon l’écran a changé.
