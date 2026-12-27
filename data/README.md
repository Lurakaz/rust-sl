# Mirror networking data

Extracted from SCP: Secret Laboratory by Northwood Studios and converted to other formats. The
terms of the game apply to these files, not the license of rust-sl. See
[License](../README.md#license).

Snapshot of the SCP: Secret Laboratory 15.0.0 dedicated server (Unity 6000.4.11f1).
These are serialized values before server configuration and runtime registration.

- `network_manager.json` contains Loader's CustomNetworkManager and its referenced
  transport. BuildSettings maps Loader to `level1` and Facility to `level2`.
  The serialized `spawnPrefabs` list is empty. Transport channels use LiteNetLib
  delivery methods (0 ReliableUnordered, 1 Sequenced, 2 ReliableOrdered,
  3 ReliableSequenced, 4 Unreliable). MTU comes from the peer or LiteNetLib's
  packet size limit at runtime. The component has no serialized MTU field.
- `hitboxes.json` maps each role (and holiday) to its CharacterModel and lists
  every HitboxIdentity as HitboxType, CenterOfMass and colliders. The model is
  posed by the first frame of its idle clip, including humanoid muscle curves.
  Entries named model@stance hold the other resting poses of SCP-096, 939 and 953.
- `animators.json` holds the AnimatorControllers of the role models (layers, masks,
  states, transitions and blend trees), their avatars, rigs and clips, and the
  thirdperson settings of every item. `GrapplePhysicsSimulator` poses the victim
  of an SCP-953. `animators.bin` has the sampled curves as
  little-endian u16, scaled by the low and range of each track.
- `ragdolls.json` holds the Rigidbodies, colliders and CharacterJoints of the
  DynamicRagdolls whose transforms the server measures to, the SCP-1507 gib
  variants by role and the loose bones of a stolen skin. Poses are relative to
  the ragdoll root and `parent` indexes the same list.
- `voice_lines.json` holds the SCP-127 and SCP-953 voice lines, the triggers
  that play them and their timings. Line numbers are the wire indices.
- `subcontrollers.json` lists the subcontrollers of each networked CharacterModel
  in AllSubcontrollers order, which is the index used by their messages.
- `prefabs.json` lists all 1,229 identities across the asset files, including
  173 prefab roots (`pathId == rootGameObjectPathId`) and 1,056 embedded objects.
  There are 340 distinct serialized asset IDs. Use `(file, pathId)` to identify
  a GameObject. Embedded objects can share an ID and have different behaviours.
  `SpawnableRoom` assigns IDs based on registration order and room instance at
  runtime. The optional `fastResourceIndex` locates 101 identities in
  `NetFastResources._resources`. Other systems also register prefabs dynamically.
- `geometry.bin` contains prefab-local collider poses and shapes, followed by
  shared mesh and terrain data. The SLG3 header stores PhysicsManager's
  contact offset and a UTF-8 prefab name index keyed by asset/component ID.
  Names can repeat across variants. Each record includes the Unity layer
  (bits 0–4), isTrigger (bit 5), and CCTV/Hitbox membership (bit 6) in a
  separate byte after the flags. Flag 1 selects Default-layer ray targets,
  flag 2 selects non-trigger colliders in the Player collision matrix and
  flag 4 marks moving door leaves. Flag 8 marks glass boxes and door
  colliders passable by SCP-106 at spawn. Flags 16, 32, 64 and 128 select
  Door, VisionBlocker, Glass and ScpOnly. Wall bits select connector geometry.
  Room keys use shared asset path IDs. Door keys namespace their component IDs.
  Chamber and connector keys use Mirror asset IDs, except for miniwave chamber
  geometry baked separately for each arrival scale. Meshes are stored as in
  the assets, and each record has its own scale, because PhysX orders the
  triangles before it scales them. Only sheared meshes include the full
  hierarchy linear transform. Sheared boxes use their eight corners and
  spheres and capsules use the maximum radial scale of their transform.
  The high four bits of the shape tag index the materials in `physics.json`.
  Props that ClutterSpawner removes outside of holidays are left out.
- `physics.json` stores the PhysicsMaterial assets as dynamic friction, static
  friction, bounciness, friction combine and bounce combine (Unity enum values),
  with Unity's default material first, and the layer collision matrix.
- `pickup_colliders.json` maps pickup and projectile asset IDs (or a negated
  item type for firearm world models) to local colliders: position, rotation,
  shape, layer with isTrigger in bit 5, and material index.
  `pickup_bodies.json` stores their Rigidbody mass, linear and angular damping.
  Both come from `pickup_colliders.py`, run after `layout.py`.
- `scene_objects.json` lists the eight Facility scene identities. Read `sceneId`
  as a u64. JavaScript Number loses precision for these IDs.
- `layout.json` stores Facility glyph coordinates in Unity scan order, compatible
  room references in registration order, holiday substitutions, embedded identity
  transforms and initial component payloads, connector templates and spawn
  weights, NetIdWaypoint targets, elevator stops, panels and travel curves,
  role spawn bounds, controller presets, movement speeds and fall settings. Run the prefab dump
  first. Each variant maps a holiday ID to a shared prefab path ID. Rooms
  register once per selected prefab while duplicate candidates retain their
  selection weight. The public beta defaults to no holiday.
  `cake` is the room's Scp559Spawnpoint with its HidePedestal flag and `trees`
  lists the Scp2536Spawnpoint poses, both read only on Christmas maps.
  BreakableGlass parts list each collider center with its CenterOfMass pivot
  and whether Scp079Recontainer uses the pane as its activator.
  The seed controls the atlas, rotations, shuffle and room selection.
  Spawn bounds use Unity's separate random stream.

`assetId` is the serialized u32 `_assetId`. All were nonzero. Mirror's
`AssetGuidToUint` casts `Guid.GetHashCode()` to uint. No GUID recovery was needed.
`visible` is 0 Default, 1 ForceHidden or 2 ForceShown. The `behaviours` array
index is Mirror's component index. Traversal visits components in GameObject
order, then child transforms depth-first, including inactive children. Transforms
are parent-local, with a separate transform on behaviours attached to descendants.
`syncDirection` is 0 ServerToClient or 1 ClientToServer, `syncMode` is 0 Observers
or 1 Owner, and `syncInterval` is in seconds.

- `room_bounds.json` stores RoomIdentifier.WorldspaceBounds of every room in
  `layout.json` (same keys) as `[min, max]` relative to the unrotated room
  root. `tools/asset-dump/bounds.py` merges the MeshRenderer bounds.
- `commands.json` holds the command trees of RemoteAdminCommandHandler,
  ClientCommandHandler and GameConsoleCommandHandler, written by
  `tools/asset-dump/commands.py` from the decompiled sources. `help` reads it.
- `reflection.json` lists the C# types, members, SyncVars and enums that `stripdown`
  can reach, with the component classes of each networked object. Written by
  `tools/asset-dump/reflection.py`, which reads the assemblies in `Managed`.
- `ra_commands.json` records the built-in RemoteAdminCommandHandler registrations
  from Northwood.SCPSL. Descriptions follow QueryProcessor's 80-character limit.
  The server expands aliases into separate entries at serialization time.

- `roles.json` maps each `RoleTypeId` to its PlayerRoleBase prefab from the
  FastResourcesDatabase: class, max health, ragdoll prefab (asset id and local
  transform), Hume Shield controller with its `ShieldOverHealth` curve keys
  `[time, value, inSlope, outSlope]` (infinite slopes are `null`), and the
  SubroutineManagerModule order. `variants` holds the holiday prefabs keyed by
  `Holiday` id. Roles without a prefab in the database keep only their id.

- `items.json` maps each `ItemType` to its ItemBase template from the
  FastResourcesDatabase: class, `ItemCategory` and, for BodyArmor, helmet and
  vest efficacy, `CivilianClassDownsidesMultiplier`, the stamina and movement
  multipliers, ammo limits `[ammo type, limit]` and category limits
  `[category, extra slots]`. The `firearm` entry holds the serialized fields of
  each firearm module and attachment. Its `animator` lists the parameters and
  the layers of the server-side AnimatorController that raise FirearmEvents or
  carry a tag: states with their motion lengths, events `[Frame, LengthFrames,
  frame rate, calls]` and transitions. `ServerDropClutter` calls index the
  `clutter` list.

- `scp914.json` maps each `ItemType` to its `Scp914ItemProcessor`: the kind,
  the outputs in `Scp914KnobSetting` order and, for ammo, `UnitPrice` with the
  previous, same and next calibers.

- `toys.json` holds the admin toy prefabs that `spawntoy` places. `toys` maps an
  asset id to its class, command name, colliders, InteractableCollider buttons,
  bullseye, label and camera limits. `meshes` maps each `PrimitiveToyType` to the
  collider of its mesh. Written by `tools/asset-dump/toys.py`.

## Regenerate from the repository root

Tested with Python 3.14. The scripts read the installation in place and must run in this order.

```sh
python -m venv tools/asset-dump/.venv
tools/asset-dump/.venv/bin/pip install -r tools/asset-dump/requirements.txt   # Scripts\ on Windows
DATA="<SCP Secret Laboratory Dedicated Server>/SCPSL_Data"
for script in dump layout bounds roles reflection hitboxes animators items scp914 toys; do
  tools/asset-dump/.venv/bin/python "tools/asset-dump/$script.py" "$DATA"
done
```

To rebuild only the embedded collision library, append `--colliders-only`
to the layout command above. Run it after the prefab dump. The game server
loads the binary via `include_bytes!` and needs no Unity installation.

The build strips type trees. UnityPy reads the native MonoBehaviour header
to preserve alignment, resolves MonoScript names and uses TypeTreeGeneratorAPI
with the installed Managed DLLs for script fields. The extractor matches the
inherited NetworkBehaviour field layout. All 123 matching classes were also
checked against assembly inheritance for this build. The 26 unresolved scripts
in these hierarchies contain only a Unity header (24 RagdollPart, one
Highlightable and one null script). None contains the Mirror sync fields.
