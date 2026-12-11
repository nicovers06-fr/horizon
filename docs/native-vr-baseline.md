# Horizon XR-00 : baseline du portage

Base du moteur : `a99099ff48af8feab1c2874e22af95aa4fbce558`. Plan :
[portage VR](native-vr-port-plan.md). Prototype isolé :
[Horizon XR Probe](../packaging/xr-probe/README.md).

- Build de référence : `RUSTFLAGS='' cargo +1.97.0 check --locked -p horizon-game --no-default-features`.
  Le manifeste de l’amont annonce Rust 1.95, mais le lock de cette révision
  demande au moins 1.97 pour Wasmtime/Cranelift. Ne pas modifier le lock du
  jeu pour contourner ce décalage. Le probe a son propre lock et Rust 1.95.
- Android : le code d’entrées Android et le feature winit `android-native-activity`
  sont de bonnes références pour l’hôte mobile. Le probe n’embarque pas le
  launcher ni le runtime des mods. Le graphe du jeu complet devra distinguer
  les fonctionnalités audio/contrôleurs, les dépendances fenêtre et le runtime
  transitoire des mods. Le retrait des features par défaut ne suffit pas à
  éliminer Wasmtime du build de référence.
- Steam Frame : l’ABI Rust ne suffit pas ; cibler le runtime
  [Steam Linux Runtime 3.0 ARM64 (Sniper)](https://partner.steamgames.com/doc/steamhardware/steamframe/loadgames)
  et inspecter les dépendances ELF avant le premier essai. Tester le chemin
  natif, pas le streaming ni la compatibilité Android de Steam Frame.
- Matériel : aucune validation de Quest 3, PICO 4 ou Steam Frame ne se déduit
  de la CI. XR-01 reste ouvert jusqu’au retour physique. Le
  [canal privé Meta](https://developers.meta.com/vr/resources/publish-release-channels-add-users/)
  est une piste pour installer depuis le téléphone sans PC, si le compte et
  le canal sont configurés. Il ne valide pas l’import des ressources Java.

**Après XR-01 :** vérifier l’interopérabilité Vulkan/wgpu 30.0.1 et le choix
de device sur le casque qui aura validé le probe, puis créer l’interface de
vues/cibles externes. Garder la boucle du jeu plat inchangée jusque-là.
