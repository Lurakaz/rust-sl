# Subsystem status

Every subsystem below has been ported in full and reviewed against the decompiled C#,
the game's assets and the automated test suite. Known differences from the original are
listed at the end of each section and in the [README](../README.md#known-limitations).

## Networking

**LiteNetLib transport.** Six channels, MTU 1024, timings from the `Loader` prefab,
ACKs, merging, fragmentation, ping and A2S queries.

**Mirror runtime.** Spawning, observers, SyncVars, RPCs, batching and `TimeSnapshot`.

**Central server and preauth.** Cached central public key, ECDSA signatures, preauth
challenges and idle mode. Server name expressions (`{player_count}`, `{if,...}`). Player
reports reach staff, the Discord webhook and Northwood. Public server list registration is
not part of the public source; see the [README](../README.md#public-server-list).

**Configuration.** `YamlConfig` with the original semantics, the dedicated server folder
layout and `config_gameplay.txt`.

## Players and administration

**Player connection.** `ReferenceHub` with its 24 components, authentication, nicknames,
badges, mutes, kicks, and persistent bans by ID or name with optional IP. The whitelist and
reserved slots are read from the original files, including files shared between servers.

**Remote Admin.** Groups and permissions, `override_password` login, the command catalog,
the sortable player list and selection by ID, game data, QR and clipboard with access control.
Commands for roles, health, god mode, noclip, bypass, teleporting, items, groups, names,
mutes, spectator visibility, the warhead, broadcasts, cleanup, effects, loadouts, rooms,
scale, gravity and the player console. Admin toys (`spawntoy`, `destroytoy`,
`visualizecolliders`): primitives with colliders, lights, text, SCP-079 cameras, waypoints,
interactables and shooting targets. Dummies driven by `dummy action` and the panel.
`reloadconfig` reapplies permissions without disconnecting anyone. `help` walks subcommands,
and `stripdown` prints networked objects with the original's types and members.

**Rounds.** Start, end, summary, restart, locks, and round and server commands.

## World

**Map generation.** 469 room identities and 135 connectors on seed 1. Walls are resolved by
raycast before lift cabins move to their floors, and the global `UnityEngine.Random` stream
is reproduced.

**Facility.** Door panels and doors, lift paths and cabin scaling, per-phase collision,
destination queues and floor locks. Glass breaks from gunfire, explosions, SCP-018, thrown
objects, the Jailbird, SCP-1509, the Micro-HID and SCP attacks. Room alarms,
`sinkhole_spawn_chance`, and lift commands to list, send, lock, unlock and teleport.

**SCP-914.** Knob, doors, `914_mode`, teleporting, and the recipes extracted from the
prefabs for pickups and inventory items.

**Structures and lockers.** Selection from the curves of the 25 prefabs, compatible spawn
points, chambers, permissions and pedestal drawers, all with collision. Personal and
experimental weapon lockers get their items, and audio recorders play for whoever interacts.

**Lighting.** Per-room light, colour and intensity, blackout timing and `overcharge` by zone
or facility. SCP-079 room and zone blackouts.

**Generators.** Access, timers, progress, SCP-079's three doors, and emergency power after
detonation. CASSIE announces generator progress and completion.

**Workstations.** Activation, power states, proximity, attachment validation and player
preferences.

**Intercom.** Proximity transmission, voice permissions, speech time, cooldown, display and
Remote Admin commands.

**Landline phones.** Dialling, ringing, busy lines, calls between handsets, distance-based
volume and automatic hang-up.

**CASSIE.** Priority queue, subtitles, and announcements for terminations, waves, generators
and SCP-079 recontainment. SCP-127 and SCP-953 comment on waves and terminations.

**Tesla gates.** Player detection, windup, discharge, cooldown and temporary disabling. The
server validates the gate and distance when the client reports a hit.

**Pocket dimension.** Progressive corrosion, random exits, item recycling, and release of
items and structures in the destination room. Exits use the player's capsule, skip doors that
lead to forbidden rooms, and include doorless room connections.

**Warhead.** Scenarios and resuming, panels, automatic activation, commands, doors, the
post-detonation outline, damage, and the summary count. Automatic Deadman Switch when both
teams run out, and DMS commands.

**Decontamination.** Seven phases, warnings and subtitles, door and lift locks, the
progressive effect and damage, Remote Admin commands, and interruption by the warhead.

## Gameplay

**Roles.** Ticket-based assignment, history, spawn points, and the holiday SCP-953 and
SCP-3114. Full `PlayerStats` (health, AHP, stamina, admin flags, Hume Shield, vigor, essence)
with per-mode recipients. All 25 damage handlers with their IDs and serialization, friendly
fire, spawn protection, effect modifiers, per-region armour penetration, and SCP damage
reductions. Death runs in the original order: a PhysX-simulated ragdoll with joints and damage
impulse, death screen, Spectator, persistent Overwatch and spectator target. The subroutine
framework validates `SubroutineMessage` in both directions.

**First-person movement.** Corrections on persistent capsule divergence, replays on real
stairs, fall damage, forced jumps, synced rotation, gravity and scale, effects, per-observer
visibility and role, grouped stamina for `Team.Dead`, noclip, position history, and lift and
helicopter sequences. See the [FPC audit](FPC.md).

**SCPs.**
- **SCP-049 and SCP-049-2:** call, sense, attack, cardiac arrest, revive health and bloodlust.
- **SCP-096:** targets by sight and damage, rage, strikes and charge against players and
  doors, gate prying and Try Not To Cry.
- **SCP-106:** stalking, submerging, attack, the pocket dimension and Hunter's Atlas.
- **SCP-939:** ripples from footsteps, doors, falling objects and players on the surface.
- **SCP-079:** cameras, doors, lockdowns, lifts, tesla gates, speaker, blackouts, scanner,
  pings, phones, map, experience and rewards.
- **SCP-3114:** disguises, slap, strangle and its audio, body indicators, dance, voice lines
  and identity history.
- **SCP-1507:** the flock with speed and regeneration, pecks on players and doors,
  vocalization, and revival of fallen flamingos.
- **SCP-953:** disguises and stolen identities, essence, hunt, strike, charm, leap, capture,
  and military disguises unlocked by waves.
- **Chaos car:** relayed frames with clamped adjustments.

**Items.**
- **Inventory:** `StartingInventories` loadouts, serials from `ItemSerialGenerator`, .NET
  dictionary order, `CmdSelectItem`, items kept on escape, armour and weight penalties.
- **Firearms:** firing, aiming, reloading, ammo correction, shot audio and damage for every
  module, including the shotgun, revolver, SCP-127, Micro-HID and the 3-X disruptor's piercing
  shot and burst.
- **Hitboxes and lag compensation:** hits use each model's `HitboxIdentity` colliders, posed by
  the model's Animator. Client-reported positions are validated against the FPC history, and
  other targets are rewound to the time of the shot, up to 400 ms.
- **Pickups:** rigidbodies simulated in PhysX against the map, using the shapes, materials,
  mass, damping and layer matrix from the assets. They ride lifts, and thrown keycards open
  doors. Search and pickup limits by category and ammo, map spawns from `ItemDistributor`, and
  room lockers with loot.
- **Usables:** consumables, grenades, SCP-018, SCP-2176, SCP-207, SCP-244, SCP-268, SCP-330,
  SCP-1344, SCP-1509, SCP-1576, SCP-1853, the Jailbird and the SCP-1507 tape.
- **Holiday content:** behind the original holiday checks. Christmas brings snowballs, coal,
  snow piles, SCP-559, SCP-956 and the SCP-2536 tree. Halloween brings the haunted SCP-330 candies.

**Respawn.** NTF and Chaos waves and mini-waves, timers, tokens, influence, spectator
priority, unit names, the helicopter, lifts, team panel, `wave` commands, faction objectives,
influence milestones and wave announcements.
