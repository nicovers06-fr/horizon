# Horizon : plan de portage VR autonome natif

**Statut :** proposition d’implémentation, pas un port déjà fonctionnel.  
**Base auditée :** [`a99099f`](https://github.com/horizon-rust/horizon/commit/a99099ff48af8feab1c2874e22af95aa4fbce558), tête de `main` lors du fork.  
**Cibles :** Meta Quest 3, Valve Steam Frame et **PICO 4 d’origine** (pas le PICO 4 Ultra).

## 1. Résultat attendu

Le jeu, le rendu et, en solo, le serveur intégré tournent **dans le casque**. Le client Rust commun utilise OpenXR et Vulkan. Pas de PC hôte, de streaming, de navigateur, de JVM ni de couche de traduction x86 pendant le jeu. Une préparation préalable des ressources Java Edition sur une autre machine est acceptable **pour le prototype uniquement** ; elle est distincte de l’autonomie en jeu. L’installation réellement sans PC est un jalon à valider avant de promettre une bêta grand public.

**Premier parcours jouable :** enfiler le casque, ouvrir hors ligne un monde de test, se déplacer et se recentrer, miner et poser un bloc avec les gâchettes, ouvrir l’inventaire et fabriquer un objet, sauvegarder, quitter puis rouvrir le monde sans perte. Les deux yeux affichent le monde et l’interface correctement. La connexion à un serveur et la parité complète du client plat sont des jalons séparés.

**Hors premier lot :** VR sociale (poses réseau à 6 DoF), gestes de combat, suivi des mains, mixed reality, HDR, shaders tiers, mods natifs, packs lourds et LOD longue distance. Ne pas modifier le protocole vanilla pour ajouter la VR.

## 2. Ce que fournit déjà Horizon

| Source auditée | À conserver ou à adapter |
|---|---|
| [Workspace Rust](https://github.com/horizon-rust/horizon/blob/a99099ff48af8feab1c2874e22af95aa4fbce558/Cargo.toml) et [architecture](https://github.com/horizon-rust/horizon/blob/a99099ff48af8feab1c2874e22af95aa4fbce558/docs/architecture.md) | Garder les mondes, règles de jeu, réseau et sauvegardes. Client et serveur sont séparables ; le package `horizon-game` lance le client. Rust 1.95 minimum à cette révision. |
| [Boucle de jeu](https://github.com/horizon-rust/horizon/blob/a99099ff48af8feab1c2874e22af95aa4fbce558/crates/horizon-client/src/game.rs) et [WindowHandler](https://github.com/horizon-rust/horizon/blob/a99099ff48af8feab1c2874e22af95aa4fbce558/crates/horizon-client/src/game/runtime/window_handler.rs) | Extraire les entrées/sorties de la boucle pilotée par winit. Conserver l’ordre du tick et le serveur intégré ; ne pas faire avancer le monde une fois par œil. |
| [Rendu wgpu](https://github.com/horizon-rust/horizon/blob/a99099ff48af8feab1c2874e22af95aa4fbce558/crates/horizon-client-render/src/gfx.rs) et [compositeur splitscreen](https://github.com/horizon-rust/horizon/blob/a99099ff48af8feab1c2874e22af95aa4fbce558/crates/horizon-client-render/src/gfx/compositor.rs) | Rendu offscreen et vues multiples déjà présents, mais le compositeur copie des images vers une fenêtre : **ce n’est pas un compositeur XR**. Réutiliser les étapes terrain/entités et leurs caches, pas la présentation fenêtre. `wgpu 30.0.1` et patch local de `wgpu-hal` à prendre en compte avant de choisir une interface HAL. |
| [Manifeste client](https://github.com/horizon-rust/horizon/blob/a99099ff48af8feab1c2874e22af95aa4fbce558/crates/horizon-client/Cargo.toml) et [état d’entrée Android](https://github.com/horizon-rust/horizon/blob/a99099ff48af8feab1c2874e22af95aa4fbce558/crates/horizon-client-render/src/android_runtime.rs) | Le socle winit `android-native-activity` et la logique manette existent. Ils ne prouvent ni un APK officiel prêt, ni la prise en charge d’un casque. Vérifier les dépendances transitives et le cycle Android sur matériel. |
| [Préparation des ressources](https://github.com/horizon-rust/horizon/blob/a99099ff48af8feab1c2874e22af95aa4fbce558/crates/horizon-prepare/src/lib.rs) | Horizon part de la copie Java Edition de l’utilisateur, exécute des exporteurs Java et produit `horizon-resources.json`. Le jeu VR consomme la sortie préparée ; ne pas embarquer le préparateur, ses binaires Java ou les fichiers Mojang dans les packages VR. |
| [Couches de l’amont](https://github.com/horizon-rust/horizon/blob/a99099ff48af8feab1c2874e22af95aa4fbce558/docs/layers.md) | Interface de vues/texture et points d’injection au plus près du moteur ; hôtes XR et adaptation produit au-dessus. Aucun type OpenXR dans le monde, le protocole ou les sauvegardes. Le jeu plat doit conserver son chemin actuel. |

### Vérifier le port communautaire avant de réécrire

Le ticket [Horizon #18325](https://github.com/horizon-rust/horizon/issues/18325) décrit un [port communautaire Vivecraft/OpenXR](https://github.com/v1nx0/horizon-vivecraft-vr) sur une ancienne révision, `c07bfa7` selon son auteur. Il constitue un **prototype de référence**, pas une preuve de fonctionnement autonome ou de compatibilité avec notre base. Le ticket identifie notamment la sélection du GPU, les vues/cibles externes, le frustum par œil, les états privés du renderer et le chargement du loader. Examiner d’abord le diff, le statut des API et les licences ; reprendre des idées plutôt qu’un gros rebase. Un mod natif seul ne règle ni l’hôte Android, ni les assets, ni l’intégration graphique avant la création du device. L’amont suit aussi [le port Android #8069](https://github.com/horizon-rust/horizon/issues/8069).

## 3. Architecture proposée

```mermaid
flowchart LR
  A["Quest 3 / PICO 4 : hôte Android ARM64"] --> X["Pont OpenXR commun : session, actions et frame"]
  F["Steam Frame : hôte SteamOS ARM64"] --> X
  X --> R["Adaptateur Vulkan / wgpu : deux vues, cibles XR"]
  X --> I["Entrées, poses, confort, interfaces 3D"]
  I --> C["Client Horizon : simulation et interactions"]
  C --> R
  C --> W["Monde, sauvegarde, serveur intégré ou distant"]
  R --> H["Compositeur OpenXR du casque"]
  D["Hôte desktop existant"] --> C
```

- **Hôte XR commun** : événements et transitions de session, disponibilité facultative des extensions, états des actions, temps prédit, poses stéréo, journal des capacités. Les hôtes de plateforme fournissent chargement du runtime, stockage privé, focus, services et journalisation. Une seule logique de jeu, deux chaînes de build.
- **Rendu** : définir une interface de vue/cible externe et une caméra par œil (pose, FOV asymétrique et projection). Sélectionner le `VkPhysicalDevice` désigné par OpenXR et une queue compatible. Éprouver `XR_KHR_vulkan_enable2` et l’intégration au backend Vulkan de wgpu **avant** de modifier le jeu : création/import des objets Vulkan compatibles, formats et flags négociés, ownership des images, changements de layout et synchronisation. Ne jamais libérer une image du runtime comme si elle appartenait à wgpu.
- **Décision d’intégration** : viser le rendu dans les textures du runtime sans lecture CPU ni copie inter-GPU. Si le test direct échoue, évaluer un rendu offscreen wgpu suivi d’une copie GPU vers les images XR sur **le même device**. En l’absence d’interop robuste, documenter le point d’extension minimal à ajouter au HAL et poser un go/no-go avant d’envisager un second renderer.
- **Cadencement** : `xrWaitFrame → xrBeginFrame → xrLocateViews(predictedDisplayTime) → acquire/wait/render/release → xrEndFrame`. Garantir la fin du travail GPU avant restitution ; pas d’acquisition si `shouldRender` est faux, soumission sans couche si nécessaire. Sur perte de focus, neutraliser les actions, suspendre correctement et sauver sans attendre le dernier événement. À la reprise, recréer session/cibles si requises, pas le monde.
- **Entrées** : action sets gameplay/UI/confort, poses grip/aim, raccourcis XR sémantiques et haptique. Utiliser les profils négociés par runtime. Le rayon de la main pilote la sélection, mais les collisions, portées et commandes restent celles de Horizon. Distinguer visée, orientation du corps, tête et déplacement room-scale ; appliquer conversion mètres/blocs (1 m = 1 bloc comme point de départ), origine flottante et arbitrage avec les collisions.
- **Confort** : jeu assis/debout, latéralité, recentrage, rotation par crans par défaut, mouvement continu réglable et vignette optionnelle. Pas de secousses, d’inclinaison de caméra imposée ou de zoom attaché à la tête. Inventaire et pause en panneaux lisibles pointables à la manette ; HUD du monde minimal. Tirs/mouvements gestuels et locomotion téléportée ne doivent pas changer les règles serveur par défaut.

## 4. Matrice des cibles

| Casque | Artefact et runtime | Essai indispensable |
|---|---|---|
| **Quest 3** | APK Android `arm64-v8a`, Rust `aarch64-linux-android`, bibliothèque native, NDK/Gradle et manifest headset Meta, loader OpenXR Android. Commencer par une activité native hors launcher desktop. | APK debug installé sur casque, Vulkan et actions Touch, 6 DoF, recentrage, sortie/reprise, session locale de 30 min. Baseline de projet 72 Hz ; 90 Hz si stable. |
| **PICO 4** | Même cœur Android ARM64 ; variante de manifest et loader compatibles PICO. Vérifier OS, version et profils d’interaction effectifs sur **le PICO 4 standard**. La doc du loader Khronos et le prérequis du sample PICO peuvent différer : noter le firmware réellement testé. | Déployer avec ADB ; vérifier profil PICO, lancement à froid, focus, reprise et thermique. C’est la cible de dimensionnement du preset Android, pas un simple contrôle d’installation. |
| **Steam Frame** | Exécutable Linux ARM64 `aarch64-unknown-linux-gnu`, Vulkan/OpenXR et runtime natifs SteamOS. Utiliser le sysroot et les bibliothèques du Devkit Client ; pas de Proton/FEX/Lepton ni de streaming pour valider la cible. | Devkit ou matériel physique, lancement depuis l’interface Steam, profil Valve si exposé (fallback du runtime sinon), démarrage autonome. Objectif Verified cité par Valve : 72 fps à 1 728 × 1 728 en jeu normal ; vérifier le guide au moment de la soumission. |

Le manifest Android, les profils d’entrée et les extensions restent adaptateurs de plateforme. Les chemins d’installation Test/Store de Meta, PICO et Valve sont **trois validations de distribution distinctes**. Pas de soumission store avant essais physiques et revue de droits.

## 5. Backlog, ordre de livraison et critères de sortie

| Lot | Implémentation | Critère de sortie |
|---|---|---|
| **XR-00 · Baseline** | Aligner les commits, lire #18325, inventorier le graphe ARM64 (`cargo tree --target`) et les dépendances desktop : audio/ALSA, gamepad, fenêtre, launcher/auth, processus de mods et backends Vulkan. Confirmer l’accès aux trois appareils. Documenter les performances desktop de référence et le chemin des ressources. | Build plat de référence et liste des dépendances bloquantes ; décision ABI/loader par cible enregistrée. |
| **XR-01 · Triangle stéréo** | Projet minimal sans assets Mojang, un APK Quest/PICO et un exécutable SteamOS. Détection runtime, actions, recadrage, lifecycle Android et frame-loop. Première intégration sur Quest 3, double contrôle PICO/Frame dès que le matériel est accessible. | Chaque cible exécute localement un triangle/cube stéréo stable, action par main, perte/reprise du focus et logs propres. Un test PC ou simulé ne valide pas ce lot sur le casque manquant. |
| **XR-02 · Contrat de rendu** | Cible XR pilotée par OpenXR, premier rendu Horizon via la même queue Vulkan ; séparer préparation du monde, vues et présentation. Commencer par deux passes et caches communs ; culling conservateur des deux yeux, transparents triés par œil si nécessaire. Multiview seulement après mesures. | Même scène synthétique à deux yeux, distinction gauche/droite correcte, pas de validation Vulkan en échec, pas de copie CPU. Comparaison non-régression du mode plat. |
| **XR-03 · Monde jouable** | Connecter tick/input et poses, génération/chargement, collisions et recadrage, rayon et actions miner/placer, barre rapide, pause, inventaire/craft. Mettre les options VR à part des sauvegardes vanilla. Préparer/importer les ressources légitimes du testeur. | Parcours solo complet (section 1), puis ouverture d’une copie de sauvegarde existante et réouverture après pause/arrêt. Aucun chemin Windows ou JVM requis sur le casque en jeu. |
| **XR-04 · Performance & parité** | Presets par casque, plafonds RAM/chunks/uploads par frame, résolution adaptative avec minimum, pas de shader pack ni d’effets lourds par défaut ; tester les ombres, transparences et audio spatial minimal. Examiner fixed foveation seulement si exposée et mesurée. Ajouter un essai LAN et un serveur vanilla de la version cible sans imposer de mod serveur. | 30 min stables sur chaque casque avec collecte des temps CPU/GPU, images ratées/reprojetées, mémoire et thermique ; vérifier terrain dense, génération et inventaire. Distinguer 72 Hz écran de 72 vraies images/s. Compatibilité serveur prouvée après authentification normale ; poses VR réseau non comprises. |
| **XR-05 · Bêta installable** | Import de ressources accessible depuis le casque ou parcours légal équivalent sans PC, audit des packages et de la licence, CI de builds ARM64, signature hors logs, versionnement et notes de compatibilité. Tests physiques puis canaux privés de test par fabricant. | Installation propre, import, premier jeu hors ligne, mise à niveau sans perte, retrait propre. Tous les casques annoncés doivent avoir un PV matériel. Sujet store ouvert tant que les règles et ressources ne sont pas validées. |

**Dépendances :** XR-00 précède XR-01 → XR-02 → XR-03 → XR-04/05. L’audit ressources et la mise en place ARM64 peuvent avancer pendant le prototype graphique. **Ordre recommandé :** Quest 3 pour lever le risque Vulkan, PICO 4 dès le premier monde pour fixer le budget, Steam Frame en parallèle dès accès matériel pour éviter que Linux devienne un port tardif. Pas d’estimation de livraison ferme avant XR-02 et la mesure d’un monde sur PICO 4.

## 6. Recette et critères de performance

- **CI par changement** : formater et vérifier les couches ; tests unitaires des matrices, repères, réassignation des actions, états de session et import/erreurs ; tests d’intégration des sauvegardes et du protocole existants ; builds du mode plat et des deux ABI ARM64. Fixtures synthétiques uniquement, pas de compte réel ni d’assets propriétaires dans la CI.
- **Recette matérielle** : installation froide, permissions, contrôleurs absents/reconnectés, passage menu système/reprise, pause longue, perte de tracking, sauvegarde et mise à jour. Scénarios VR assis/debout, gaucher/droitier, faible lumière et changement de casque sans supposer un profil identique.
- **Mesures reproductibles** : même seed, scène et trajet ; journaliser révision, firmware, runtime/loader, fréquence, résolution par œil, température, RSS maximale, CPU/GPU p95/p99, images ratées et reprojection. Budget à **72 Hz : 13,89 ms** ; **90 Hz : 11,11 ms** ; conserver une marge pour le runtime. Cible interne initiale : p95 CPU et GPU ≤ 85 % du budget, moins de 1 % des frames applicatives ratées ou reprojetées en exploration stabilisée, pas de perte de session au test de chauffe. Seuils projet à recalibrer sur traces, pas exigences constructeur.
- **Régression** : mêmes seeds/règles et mêmes sauvegardes en plat ; l’option XR désactivée ne doit changer ni le protocole ni le chemin classique de rendu. Benchmark XR sans lecture CPU d’images ni rendu complet du monde deux fois pour la simulation.

## 7. Ressources et distribution : point bloquant

1. **Prototype** : préparer sur un poste autorisé les ressources de la copie Java Edition du testeur, hors dépôt, au format amont ; importer par sélection de dossier/paquet (SAF sur Android comme piste) dans le stockage app. Valider version, schéma, empreintes et place disque ; refuser paths sortants, copies partielles et packages trop gros. Pas de partage du bundle de ressources entre testeurs, ni transfert de jetons d’un appareil à l’autre.
2. **Bêta** : comparer un flux officiel de préparation/téléchargement et une procédure d’import guidée entièrement faisable depuis le casque avec une copie légitime. Si l’étape Java/PC reste indispensable, annoncer cette limite ou valider un autre parcours avant de qualifier l’installation de « sans PC ». Les ressources officielles et les exporteurs ne sont pas du contenu à redistribuer par défaut.
3. **Publication** : conserver licence, avis de provenance et code source pertinent. Vérifier compatibilité LGPL-3.0-or-later et obligations de modification/reliaison selon le mode de liaison et le canal, licences du loader, des apports du port communautaire et du branding, et règles Minecraft/plateformes. Pas d’assets/JARs Mojang dans le fork, les APK, les releases ni les caches CI publics. Ne promettre aucune approbation par une boutique.

## Références techniques

- [OpenXR 1.1, Khronos](https://registry.khronos.org/OpenXR/specs/1.1/html/xrspec.html) et [exemple Vulkan du binding Rust OpenXR](https://docs.rs/crate/openxr/latest/source/examples/vulkan.rs).
- Meta : [SDK OpenXR natif](https://developers.meta.com/vr/documentation/native/native-openxr-sdk-sample/), [instance/session Android](https://developers.meta.com/vr/documentation/native/android/mobile-openxr-instance-session/), [manifest](https://developers.meta.com/vr/documentation/native/android/mobile-native-manifest/) et [critère de performance Quest](https://developers.meta.com/vr/resources/vrc-quest-performance-1/).
- PICO : [démarrage natif](https://developer.picoxr.com/document/native/openxr-sdk-quickstart/), [documentation du loader](https://developer.picoxr.com/document/native/) et [fiche du PICO 4](https://www.picoxr.com/fr/products/pico4/specs).
- Valve : [moteurs personnalisés sur Steam Frame](https://partner.steamgames.com/doc/steamhardware/steamframe/engines/custom?language=english), [évaluation Standalone Verified](https://partner.steamgames.com/doc/steamhardware/steamframe/compat), [mesures de performance](https://partner.steamgames.com/doc/steamhardware/steamframe/compat/perf_criteria) et [contrôleurs](https://partner.steamgames.com/doc/steamhardware/steamframe/input?l=english).
- [Cibles de compilation de Rust](https://doc.rust-lang.org/stable/rustc/platform-support.html).
