# Embedded solo host

This is an engine integration seam, not a feature exposed by the XR probe APK.
Android touch, Android OpenXR and Linux OpenXR can use the same local-only
server and client protocol. They must still adapt each platform's inputs and
rendering to it.

## Lifecycle

1. The host stages a separate writable world copy in its private
   `saves/<name>` directory and makes the player's own prepared resources
   available separately. No packaged test map or registry dump substitutes
   for the required prepared resources.
2. On a worker, resolve `SoloPaths::existing`. It validates the locations
   and manifest without importing, upgrading or creating anything. Then
   `horizon_game::prepare_embedded_solo` installs the standard platform services
   without loading mods and runs Horizon's registration and headless resource
   preparation once per standalone process. A failure after registration
   begins requires relaunching the process, not trying a second registry.
3. `SoloEngine::open` starts the existing integrated server for the selected
   copy. It opens no listener and uses an offline local player. The caller
   polls `SoloSession::poll_ready`, which starts the desktop client's ordinary
   in-memory login and configuration session. Do not treat readiness as a
   playable world: wait for the game's authoritative Play packets, and decode
   chunks with the same block registry.
4. Disconnect the client and call `SoloSession::stop` off the UI/render
   thread to finish saving and release the lock. Reopen with the same
   offline player name to reuse player data. Do not overwrite or rename the
   staged paths while the engine owns them.

## Release gate

Before producing a new play-test APK, run the real integration against a
private copy: join, target a face, place a block through Play packets, see the
server's update, stop, reopen, and check that the edit persists while the
original save is unchanged. Android phone and headset must exercise the
same authority path, with touch controls absent on the headset. A compile
check, protocol fixture or visible change in the old demo is not this test.

No Mojang resources are included in the repository or a distributed APK.
Use the player's legitimately obtained data prepared for the version expected
by the current branch; see [Native client](native-client.md).

### Headless smoke entry point

With a **disposable copy** of a creative world, put a block in the given
offline player's selected hotbar slot and spawn that player within reach of
a supporting block. Pass the coordinates of the empty cell above the support
and the two expected numeric block state IDs from the prepared registry:

```sh
cargo run --locked --no-default-features -p horizon-game --example embedded_solo_smoke -- \
  /absolute/prepared/resources /absolute/private/root fixture OfflinePlayer \
  X Y Z BEFORE_STATE PLACED_STATE
```

Isolate the environment as described in [AGENTS.md](../AGENTS.md). Do not
point the test at an original save: it sends a real use-on-block packet and
persists the change. The smoke program waits for the server-owned block
state, not its sequence acknowledgement, and joins a fresh session to prove
the edit survives. An external fixture harness should hash its untouched
original before and after the test. The APK does not ship this command.
