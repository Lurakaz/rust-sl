# First-person control on the server

This audit covers the 127 files of `PlayerRoles.FirstPersonControl` and its sub-namespaces in
15.0. The server receives position, rotation and state from the client, simulates the capsule,
and publishes the result to each observer. Rust paths below are relative to
`crates/sl-game/src`.

| C# group | Files | Implementation and limits |
| --- | ---: | --- |
| FirstPersonControl | 28 | `movement.rs`, `movement/motor.rs` and `movement/providers.rs` handle state, camera, falling, crouching, noclip, speed and stamina. `layout/geometry.rs` resolves collisions. `movement/combat.rs` keeps the position history used to rewind players without touching the scene. `movement/controllers.rs` syncs scale and gravity. |
| NetworkMessages | 10 | `incoming.rs`, `movement.rs` and `movement/controllers.rs` handle position deltas, per-role corrections, jumps, rotation, falling and noclip. For forced rotation, the `GeneratedNetworkCode` registration selects `Vector2`. |
| Spawnpoints | 13 | `layout` and `roles.rs` pick the room, bounds, conditional point and sequence from the prefab data. `RoleSpawnpointVisualizer` is editor-only. |
| SpawnSequences | 4 | `layout/elevators/spawning.rs` drives per-lift sequences. No prefab uses `BulkheadRoleSpawnpoint`, so the Bulkhead sequence never runs in the original either. |
| NtfHelicopter | 10 | `layout/helicopter.rs` handles the animator state, RPCs, rope assignment and rappelling. The four `HelicopterVerletRope` ropes are simulated from the landing pose. The original skips the Animator bob on dedicated servers, and so does rust-sl. NTF waves raise both events, and a mini-wave restarts the sequence. |
| CharacterModels and Thirdperson | 14 | Model, bone and curve interfaces are client-side. `movement/hitboxes.rs` uses each model's colliders. `movement/animator.rs` evaluates the Animators extracted from the assets (layers, blend trees, transitions and humanoid muscles), and `movement/bodies.rs` feeds them the way the original subcontrollers do. `movement/grapple.rs` poses SCP-953's victim and their body with the original Animator. Footsteps follow the walk blend tree, and SCP-1507 hops behind the capsule with enlarged colliders. |
| Thirdperson.Subcontrollers | 32 | `movement/thirdperson.rs` syncs emotions, damage events, destroyed parts, and the models and weapons that send RPCs. Pose, culling, IK and rendering stay on the client. |
| OverlayAnims and Wearables | 16 | `movement/thirdperson.rs` and `inventory.rs` send armour parts. Search and flashbang animations are driven by item events on the client. |

## Approximations

- Look-at and hand IK use an in-house solver, because Unity's is closed source.
- Interrupted transitions, `FeetStabilizer` and SCP-096's roller-gate prying are approximate.
- When the messages of a client come late and something is in the way, `movement/motor.rs` walks
  along the positions it sent and jumps where it jumped, at the fastest speed the client had on the
  way. The original always goes straight to the last position at the last speed, so it stays behind
  at corners, on ledges and after a sprint, and sends the player back.

## Still to verify against the client

- `FpcMotor` reads `IMovementInputOverride` for the local player, and the server validates the
  destination it receives. Input filtering and the arms of `FpcSpectatableModule` are
  client-side. The server syncs the observed role, effects and attributes.
- The tests in `movement/replay.rs` drive a second `Motor` as the client through every door
  and lift of the map, with latency and jitter, and expect no corrections. The collision
  resolver still needs comparing against captures of the Unity controller.
- Movement modifiers combine inventory, effects and the implemented modules. Admin toys serve as
  reference points for relative positions.
- A role's state is resent when an observer sees it again. Every new subroutine with
  `ServerWriteRpc` must register its initial state in `movement.rs`.
