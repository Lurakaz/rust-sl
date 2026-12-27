// Written by `cargo run -p sl-csharp`. Do not change it by hand.
#nullable enable
using System;
using System.Collections.Generic;
using System.Numerics;

using Patina;

static class Generated
{
    public static bool Event(uint id, ref Reader r, Writer w)
    {
        switch (id)
        {
            case 0xd6fd6b54: Program.Copy<ServerTick>(ref r, w); return true;
            case 0x17242997: Program.Copy<WaitingForPlayers>(ref r, w); return true;
            case 0x7a192995: Program.Copy<RoundStarting>(ref r, w); return true;
            case 0xb9b72240: Program.Copy<RoundStarted>(ref r, w); return true;
            case 0x3bf512f8: Program.Copy<RoundEndCheck>(ref r, w); return true;
            case 0xf0c3bd95: Program.Copy<RoundEnding>(ref r, w); return true;
            case 0x3479a0a2: Program.Copy<RoundEnded>(ref r, w); return true;
            case 0x18f75dd3: Program.Copy<RoundRestarted>(ref r, w); return true;
            case 0x285a3dc4: Program.Copy<ServerShutdown>(ref r, w); return true;
            case 0xa255e166: Program.Copy<MapGenerating>(ref r, w); return true;
            case 0x210dd3bd: Program.Copy<MapGenerated>(ref r, w); return true;
            case 0xb5600556: Program.Copy<CommandExecuting>(ref r, w); return true;
            case 0x7c92f734: Program.Copy<CommandExecuted>(ref r, w); return true;
            case 0x7f94a5d2: Program.Copy<BanIssuing>(ref r, w); return true;
            case 0x5ab0f241: Program.Copy<BanIssued>(ref r, w); return true;
            case 0xed1aebfe: Program.Copy<BanRevoking>(ref r, w); return true;
            case 0x1424c95d: Program.Copy<BanRevoked>(ref r, w); return true;
            case 0xc3963d6d: Program.Copy<AdminChatSending>(ref r, w); return true;
            case 0xec79415f: Program.Copy<AdminChatSent>(ref r, w); return true;
            case 0x8f6bfca2: Program.Copy<PluginMessage>(ref r, w); return true;
            case 0xae308a7c: Program.Copy<PlayerPreAuthenticating>(ref r, w); return true;
            case 0x0660472d: Program.Copy<PlayerJoined>(ref r, w); return true;
            case 0x00e0041d: Program.Copy<PlayerLeft>(ref r, w); return true;
            case 0x4a74ba74: Program.Copy<PlayerKicking>(ref r, w); return true;
            case 0x7cf7385b: Program.Copy<PlayerKicked>(ref r, w); return true;
            case 0x3f5b730f: Program.Copy<PlayerBanning>(ref r, w); return true;
            case 0x918d1b2a: Program.Copy<PlayerBanned>(ref r, w); return true;
            case 0xead6b66f: Program.Copy<PlayerMuting>(ref r, w); return true;
            case 0x70f3c910: Program.Copy<PlayerMuted>(ref r, w); return true;
            case 0xabf8e8e8: Program.Copy<PlayerUnmuting>(ref r, w); return true;
            case 0x587b7779: Program.Copy<PlayerUnmuted>(ref r, w); return true;
            case 0xc3cb7ef3: Program.Copy<PlayerReporting>(ref r, w); return true;
            case 0x137bff88: Program.Copy<PlayerReported>(ref r, w); return true;
            case 0x82bdbef2: Program.Copy<CheaterReporting>(ref r, w); return true;
            case 0x2a9e6513: Program.Copy<CheaterReported>(ref r, w); return true;
            case 0x9ab79ee3: Program.Copy<PlayerChangingNickname>(ref r, w); return true;
            case 0xdfb7e4b8: Program.Copy<PlayerChangedNickname>(ref r, w); return true;
            case 0xf1f14c19: Program.Copy<PlayerChangingGroup>(ref r, w); return true;
            case 0x14a08e74: Program.Copy<PlayerChangedGroup>(ref r, w); return true;
            case 0xa049751a: Program.Copy<PlayerChangingBadge>(ref r, w); return true;
            case 0xaf4e0daf: Program.Copy<PlayerChangedBadge>(ref r, w); return true;
            case 0x875399a9: Program.Copy<PlayerChangedSetting>(ref r, w); return true;
            case 0x339b38d3: Program.Copy<PlayerGotAchievement>(ref r, w); return true;
            case 0x115fd6cf: Program.Copy<PlayerChangingRole>(ref r, w); return true;
            case 0x651e2ad2: Program.Copy<PlayerChangedRole>(ref r, w); return true;
            case 0xe850c9c6: Program.Copy<PlayerSpawning>(ref r, w); return true;
            case 0x651785db: Program.Copy<PlayerSpawned>(ref r, w); return true;
            case 0x8d78fc58: Program.Copy<PlayerReceivingLoadout>(ref r, w); return true;
            case 0xd533e1b9: Program.Copy<PlayerReceivedLoadout>(ref r, w); return true;
            case 0xdcff7992: Program.Copy<PlayerHurting>(ref r, w); return true;
            case 0x400bf3d6: Program.Copy<PlayerHurt>(ref r, w); return true;
            case 0x15b72858: Program.Copy<PlayerDying>(ref r, w); return true;
            case 0x8118e1b5: Program.Copy<PlayerDied>(ref r, w); return true;
            case 0xc2d811fc: Program.Copy<RagdollSpawning>(ref r, w); return true;
            case 0x0988f0b4: Program.Copy<RagdollSpawned>(ref r, w); return true;
            case 0xe57cb21a: Program.Copy<PlayerEscaping>(ref r, w); return true;
            case 0x1ea9b993: Program.Copy<PlayerEscaped>(ref r, w); return true;
            case 0xaf52f006: Program.Copy<PlayerCuffing>(ref r, w); return true;
            case 0x9ca6d5e5: Program.Copy<PlayerCuffed>(ref r, w); return true;
            case 0x71a89af6: Program.Copy<PlayerUncuffing>(ref r, w); return true;
            case 0x77e58d0b: Program.Copy<PlayerUncuffed>(ref r, w); return true;
            case 0x188cfa35: Program.Copy<PlayerUpdatingEffect>(ref r, w); return true;
            case 0xc3346f4e: Program.Copy<PlayerUpdatedEffect>(ref r, w); return true;
            case 0xabf9d66c: Program.Copy<HumeShieldBroken>(ref r, w); return true;
            case 0x1cd81b11: Program.Copy<PlayerChangedSpectator>(ref r, w); return true;
            case 0x8226e9f9: Program.Copy<PlayerJumped>(ref r, w); return true;
            case 0x7ebcf13d: Program.Copy<PlayerChangedMovement>(ref r, w); return true;
            case 0x283470b5: Program.Copy<PlayerChangedRoom>(ref r, w); return true;
            case 0xcad86641: Program.Copy<PlayerChangedZone>(ref r, w); return true;
            case 0x29220abb: Program.Copy<PlayerTogglingNoclip>(ref r, w); return true;
            case 0x84d854b0: Program.Copy<PlayerToggledNoclip>(ref r, w); return true;
            case 0x09d88d36: Program.Copy<PlayerEnteringPocket>(ref r, w); return true;
            case 0x026ecfb1: Program.Copy<PlayerEnteredPocket>(ref r, w); return true;
            case 0x143f9ee5: Program.Copy<PlayerLeavingPocket>(ref r, w); return true;
            case 0xf315a254: Program.Copy<PlayerLeftPocket>(ref r, w); return true;
            case 0x18f8584e: Program.Copy<PlayerEnteringHazard>(ref r, w); return true;
            case 0xc478c9ed: Program.Copy<PlayerEnteredHazard>(ref r, w); return true;
            case 0xaeb0ed1b: Program.Copy<PlayerLeftHazard>(ref r, w); return true;
            case 0xda275bda: Program.Copy<PlayerSendingVoice>(ref r, w); return true;
            case 0x087143ce: Program.Copy<PlayerReceivingVoice>(ref r, w); return true;
            case 0x617a50e2: Program.Copy<PlayerUsingIntercom>(ref r, w); return true;
            case 0x105ed9d4: Program.Copy<PlayerUsedIntercom>(ref r, w); return true;
            case 0x397deb42: Program.Copy<PlayerChangingItem>(ref r, w); return true;
            case 0x578ca3d9: Program.Copy<PlayerChangedItem>(ref r, w); return true;
            case 0x90349e21: Program.Copy<PlayerDroppingItem>(ref r, w); return true;
            case 0xf077f7c4: Program.Copy<PlayerDroppedItem>(ref r, w); return true;
            case 0x9fac43fe: Program.Copy<PlayerDroppingAmmo>(ref r, w); return true;
            case 0x98e46f2b: Program.Copy<PlayerDroppedAmmo>(ref r, w); return true;
            case 0x0d1d6f5f: Program.Copy<PlayerSearchingPickup>(ref r, w); return true;
            case 0xb7f7005d: Program.Copy<PlayerPickingUp>(ref r, w); return true;
            case 0xbf11b607: Program.Copy<PlayerPickedUp>(ref r, w); return true;
            case 0x3cb2381e: Program.Copy<PlayerUsingItem>(ref r, w); return true;
            case 0x8f0f89f9: Program.Copy<PlayerUsedItem>(ref r, w); return true;
            case 0x1cfdcae4: Program.Copy<PlayerCancellingItem>(ref r, w); return true;
            case 0x8f744547: Program.Copy<PlayerCancelledItem>(ref r, w); return true;
            case 0xde0035e3: Program.Copy<PlayerThrowingProjectile>(ref r, w); return true;
            case 0xf3959a49: Program.Copy<PlayerThrewProjectile>(ref r, w); return true;
            case 0xe9df6ec9: Program.Copy<PlayerFlippingCoin>(ref r, w); return true;
            case 0x580c4c56: Program.Copy<PlayerFlippedCoin>(ref r, w); return true;
            case 0x1dc43da1: Program.Copy<PlayerInspectingItem>(ref r, w); return true;
            case 0x81ec2cc6: Program.Copy<PlayerInspectedItem>(ref r, w); return true;
            case 0x070f774a: Program.Copy<PlayerTogglingLight>(ref r, w); return true;
            case 0x64b1952f: Program.Copy<PlayerToggledLight>(ref r, w); return true;
            case 0x2506aa9b: Program.Copy<PlayerTogglingRadio>(ref r, w); return true;
            case 0x25773452: Program.Copy<PlayerToggledRadio>(ref r, w); return true;
            case 0x560353bd: Program.Copy<PlayerChangingRadioRange>(ref r, w); return true;
            case 0xa6254372: Program.Copy<PlayerChangedRadioRange>(ref r, w); return true;
            case 0x4f4da773: Program.Copy<PlayerTakingCandy>(ref r, w); return true;
            case 0x06405866: Program.Copy<PlayerTookCandy>(ref r, w); return true;
            case 0xbb9fbee0: Program.Copy<PlayerShooting>(ref r, w); return true;
            case 0x86c3601b: Program.Copy<PlayerShot>(ref r, w); return true;
            case 0x4bae5230: Program.Copy<PlayerDryFiring>(ref r, w); return true;
            case 0x027731b3: Program.Copy<PlayerDryFired>(ref r, w); return true;
            case 0x1b1db3b1: Program.Copy<PlayerReloading>(ref r, w); return true;
            case 0x20cb89a8: Program.Copy<PlayerReloaded>(ref r, w); return true;
            case 0x40f575b7: Program.Copy<PlayerUnloading>(ref r, w); return true;
            case 0x8990e6da: Program.Copy<PlayerUnloaded>(ref r, w); return true;
            case 0x41b52fef: Program.Copy<PlayerAimed>(ref r, w); return true;
            case 0x23905a87: Program.Copy<PlayerChangingAttachments>(ref r, w); return true;
            case 0x95da9f1e: Program.Copy<PlayerChangedAttachments>(ref r, w); return true;
            case 0x60e46a4e: Program.Copy<PlayerTogglingWeaponLight>(ref r, w); return true;
            case 0x58262beb: Program.Copy<PlayerToggledWeaponLight>(ref r, w); return true;
            case 0x1115b5e6: Program.Copy<HitmarkerSending>(ref r, w); return true;
            case 0x51f31168: Program.Copy<HitmarkerSent>(ref r, w); return true;
            case 0x47b0bb19: Program.Copy<WindowDamaging>(ref r, w); return true;
            case 0x41ea8672: Program.Copy<WindowDamaged>(ref r, w); return true;
            case 0x14ce3786: Program.Copy<ShootingTargetDamaging>(ref r, w); return true;
            case 0x1eef9bb9: Program.Copy<ShootingTargetDamaged>(ref r, w); return true;
            case 0xdaaaf6b1: Program.Copy<PlayerInteractingDoor>(ref r, w); return true;
            case 0xca9c1ffa: Program.Copy<PlayerInteractedDoor>(ref r, w); return true;
            case 0xf0cefa8c: Program.Copy<PlayerInteractingElevator>(ref r, w); return true;
            case 0xaff89d33: Program.Copy<PlayerInteractedElevator>(ref r, w); return true;
            case 0x2c8f51b3: Program.Copy<PlayerInteractingLocker>(ref r, w); return true;
            case 0x176fdc78: Program.Copy<PlayerInteractedLocker>(ref r, w); return true;
            case 0x6ddb7ee5: Program.Copy<PlayerInteractingGenerator>(ref r, w); return true;
            case 0x311dc822: Program.Copy<PlayerInteractedGenerator>(ref r, w); return true;
            case 0x27ac0d76: Program.Copy<PlayerUnlockingGenerator>(ref r, w); return true;
            case 0x9960599c: Program.Copy<PlayerUnlockedGenerator>(ref r, w); return true;
            case 0x78714e51: Program.Copy<PlayerOpeningGenerator>(ref r, w); return true;
            case 0x3e9c7bd0: Program.Copy<PlayerOpenedGenerator>(ref r, w); return true;
            case 0x0bcbd0ec: Program.Copy<PlayerClosingGenerator>(ref r, w); return true;
            case 0x5a613f43: Program.Copy<PlayerClosedGenerator>(ref r, w); return true;
            case 0x96663f3b: Program.Copy<PlayerActivatingGenerator>(ref r, w); return true;
            case 0xcc261dda: Program.Copy<PlayerActivatedGenerator>(ref r, w); return true;
            case 0x0e555d1a: Program.Copy<PlayerDeactivatingGenerator>(ref r, w); return true;
            case 0x56bf768d: Program.Copy<PlayerDeactivatedGenerator>(ref r, w); return true;
            case 0x29c98c4e: Program.Copy<GeneratorEngaging>(ref r, w); return true;
            case 0x48ba2389: Program.Copy<GeneratorEngaged>(ref r, w); return true;
            case 0xf7dec28a: Program.Copy<PlayerInteractingToy>(ref r, w); return true;
            case 0x8cc927c3: Program.Copy<PlayerInteractedToy>(ref r, w); return true;
            case 0xb5010557: Program.Copy<PlayerAbortedToy>(ref r, w); return true;
            case 0xa93b3cb0: Program.Copy<TeslaTriggering>(ref r, w); return true;
            case 0x66de127b: Program.Copy<TeslaTriggered>(ref r, w); return true;
            case 0x8a801032: Program.Copy<DoorDamaging>(ref r, w); return true;
            case 0x6ddd51a1: Program.Copy<DoorDamaged>(ref r, w); return true;
            case 0x2d695044: Program.Copy<DoorRepairing>(ref r, w); return true;
            case 0x85389b17: Program.Copy<DoorRepaired>(ref r, w); return true;
            case 0xffe0b93b: Program.Copy<DoorLockChanged>(ref r, w); return true;
            case 0x514e4327: Program.Copy<ElevatorChanged>(ref r, w); return true;
            case 0xddcc89bc: Program.Copy<RoomLightsChanged>(ref r, w); return true;
            case 0x3befa21a: Program.Copy<RoomColorChanged>(ref r, w); return true;
            case 0x3736e966: Program.Copy<PickupCreated>(ref r, w); return true;
            case 0x79e3ed29: Program.Copy<PickupDestroyed>(ref r, w); return true;
            case 0xc2cdb196: Program.Copy<ItemSpawning>(ref r, w); return true;
            case 0x30ab74f9: Program.Copy<ItemSpawned>(ref r, w); return true;
            case 0x9e8fa36a: Program.Copy<ProjectileExploding>(ref r, w); return true;
            case 0x508cba7f: Program.Copy<ProjectileExploded>(ref r, w); return true;
            case 0x9c294669: Program.Copy<ExplosionSpawning>(ref r, w); return true;
            case 0xea9140e6: Program.Copy<ExplosionSpawned>(ref r, w); return true;
            case 0xa04576c5: Program.Copy<WarheadStarting>(ref r, w); return true;
            case 0xf92c6002: Program.Copy<WarheadStarted>(ref r, w); return true;
            case 0x5ddb9494: Program.Copy<WarheadStopping>(ref r, w); return true;
            case 0x746a306d: Program.Copy<WarheadStopped>(ref r, w); return true;
            case 0x2cdac453: Program.Copy<WarheadDetonating>(ref r, w); return true;
            case 0x1da95a38: Program.Copy<WarheadDetonated>(ref r, w); return true;
            case 0x3910a9f5: Program.Copy<DeadmanActivating>(ref r, w); return true;
            case 0x1c84a750: Program.Copy<DeadmanActivated>(ref r, w); return true;
            case 0xc0df8601: Program.Copy<PlayerUsingWarheadLever>(ref r, w); return true;
            case 0x71f564f4: Program.Copy<PlayerUsedWarheadLever>(ref r, w); return true;
            case 0x29be534d: Program.Copy<PlayerUnlockingWarhead>(ref r, w); return true;
            case 0x8a8e4fd7: Program.Copy<PlayerUnlockedWarhead>(ref r, w); return true;
            case 0x21c0891a: Program.Copy<DecontaminationAnnounced>(ref r, w); return true;
            case 0x5cc4e35a: Program.Copy<DecontaminationStarting>(ref r, w); return true;
            case 0x75705b5d: Program.Copy<DecontaminationStarted>(ref r, w); return true;
            case 0x10d3e0a6: Program.Copy<CassieQueuing>(ref r, w); return true;
            case 0x9471896e: Program.Copy<CassieQueued>(ref r, w); return true;
            case 0x26c5d73b: Program.Copy<CassiePlaying>(ref r, w); return true;
            case 0x21b3150b: Program.Copy<CassieFinished>(ref r, w); return true;
            case 0xfc7647e8: Program.Copy<ScpTerminationAnnouncing>(ref r, w); return true;
            case 0xdb1cd533: Program.Copy<WaveRespawning>(ref r, w); return true;
            case 0x084ad9d4: Program.Copy<WaveRespawned>(ref r, w); return true;
            case 0xdbc2e880: Program.Copy<WaveArriving>(ref r, w); return true;
            case 0x6eadab83: Program.Copy<WaveArrived>(ref r, w); return true;
            case 0x4931eb7e: Program.Copy<InfluenceChanging>(ref r, w); return true;
            case 0x291f10e4: Program.Copy<InfluenceChanged>(ref r, w); return true;
            case 0x454fe184: Program.Copy<Scp914Activating>(ref r, w); return true;
            case 0x51a03bc3: Program.Copy<Scp914Activated>(ref r, w); return true;
            case 0x988c0ed9: Program.Copy<Scp914KnobChanging>(ref r, w); return true;
            case 0x4f978760: Program.Copy<Scp914KnobChanged>(ref r, w); return true;
            case 0x2c889e5f: Program.Copy<Scp914ProcessingPickup>(ref r, w); return true;
            case 0x245788ba: Program.Copy<Scp914ProcessedPickup>(ref r, w); return true;
            case 0x34929f07: Program.Copy<Scp914ProcessingPlayer>(ref r, w); return true;
            case 0x563eeeba: Program.Copy<Scp914ProcessedPlayer>(ref r, w); return true;
            case 0xe50cd568: Program.Copy<Scp914ProcessingItem>(ref r, w); return true;
            case 0x02d3e125: Program.Copy<Scp914ProcessedItem>(ref r, w); return true;
            case 0xb52b67d2: Program.Copy<Scp049Attacking>(ref r, w); return true;
            case 0xef36bba1: Program.Copy<Scp049Attacked>(ref r, w); return true;
            case 0xbba77a4a: Program.Copy<Scp049StartingResurrection>(ref r, w); return true;
            case 0x6a48611d: Program.Copy<Scp049Resurrecting>(ref r, w); return true;
            case 0xe7c5e60e: Program.Copy<Scp049Resurrected>(ref r, w); return true;
            case 0x73fd29da: Program.Copy<Scp049UsingCall>(ref r, w); return true;
            case 0x592385d9: Program.Copy<Scp049UsedCall>(ref r, w); return true;
            case 0x7b978549: Program.Copy<Scp049UsingSense>(ref r, w); return true;
            case 0x9602545c: Program.Copy<Scp049UsedSense>(ref r, w); return true;
            case 0x9e76475f: Program.Copy<Scp049LostTarget>(ref r, w); return true;
            case 0x3c2acd20: Program.Copy<Scp049KilledTarget>(ref r, w); return true;
            case 0xb02daa7f: Program.Copy<Scp0492ConsumingCorpse>(ref r, w); return true;
            case 0x6c9fca6e: Program.Copy<Scp0492ConsumedCorpse>(ref r, w); return true;
            case 0xa6dad4b9: Program.Copy<Scp079ChangingCamera>(ref r, w); return true;
            case 0xd355821e: Program.Copy<Scp079ChangedCamera>(ref r, w); return true;
            case 0x0328edf0: Program.Copy<Scp079GainingExperience>(ref r, w); return true;
            case 0x62b6f4ed: Program.Copy<Scp079GainedExperience>(ref r, w); return true;
            case 0x9aa50788: Program.Copy<Scp079LevelingUp>(ref r, w); return true;
            case 0x387b0233: Program.Copy<Scp079LeveledUp>(ref r, w); return true;
            case 0x97e5033c: Program.Copy<Scp079LockingDoor>(ref r, w); return true;
            case 0xe2ca8d73: Program.Copy<Scp079LockedDoor>(ref r, w); return true;
            case 0x34252505: Program.Copy<Scp079UnlockingDoor>(ref r, w); return true;
            case 0xf1b7830c: Program.Copy<Scp079UnlockedDoor>(ref r, w); return true;
            case 0x566c235d: Program.Copy<Scp079LockingRoom>(ref r, w); return true;
            case 0xa6ef728e: Program.Copy<Scp079LockedRoom>(ref r, w); return true;
            case 0xd92c81ad: Program.Copy<Scp079UnlockedRoom>(ref r, w); return true;
            case 0x1c30d837: Program.Copy<Scp079BlackingOutRoom>(ref r, w); return true;
            case 0xba9617be: Program.Copy<Scp079BlackedOutRoom>(ref r, w); return true;
            case 0x1407172d: Program.Copy<Scp079BlackingOutZone>(ref r, w); return true;
            case 0x7cfd5170: Program.Copy<Scp079BlackedOutZone>(ref r, w); return true;
            case 0xd04b6c6c: Program.Copy<Scp079UsingTesla>(ref r, w); return true;
            case 0x4916a97f: Program.Copy<Scp079UsedTesla>(ref r, w); return true;
            case 0x927521cd: Program.Copy<Scp079Pinging>(ref r, w); return true;
            case 0x3c16dc9c: Program.Copy<Scp079Pinged>(ref r, w); return true;
            case 0x3087e585: Program.Copy<Scp079Recontaining>(ref r, w); return true;
            case 0xd5f29b10: Program.Copy<Scp079Recontained>(ref r, w); return true;
            case 0x941f105f: Program.Copy<Scp079LosingSignal>(ref r, w); return true;
            case 0x107d2cd1: Program.Copy<Scp079LostSignal>(ref r, w); return true;
            case 0xeba50b99: Program.Copy<Scp079StartedScan>(ref r, w); return true;
            case 0xcd53354d: Program.Copy<Scp079FinishedScan>(ref r, w); return true;
            case 0x86d8d5d9: Program.Copy<Scp096AddingTarget>(ref r, w); return true;
            case 0x1c45e842: Program.Copy<Scp096AddedTarget>(ref r, w); return true;
            case 0xabf2f763: Program.Copy<Scp096Enraging>(ref r, w); return true;
            case 0x8f785722: Program.Copy<Scp096Enraged>(ref r, w); return true;
            case 0xb3751310: Program.Copy<Scp096ChangedState>(ref r, w); return true;
            case 0x208b3bcd: Program.Copy<Scp096Charging>(ref r, w); return true;
            case 0x03a3156c: Program.Copy<Scp096Charged>(ref r, w); return true;
            case 0xedc43a44: Program.Copy<Scp096PryingGate>(ref r, w); return true;
            case 0x617aaae5: Program.Copy<Scp096PriedGate>(ref r, w); return true;
            case 0xebb455c1: Program.Copy<Scp096TryingNotToCry>(ref r, w); return true;
            case 0x9dfa7e04: Program.Copy<Scp096TriedNotToCry>(ref r, w); return true;
            case 0x497048d1: Program.Copy<Scp096StartedCrying>(ref r, w); return true;
            case 0x2df40bde: Program.Copy<Scp096Attacking>(ref r, w); return true;
            case 0x6c478289: Program.Copy<Scp096Attacked>(ref r, w); return true;
            case 0x51a0f02c: Program.Copy<Scp106Attacking>(ref r, w); return true;
            case 0x1810a3bb: Program.Copy<Scp106Attacked>(ref r, w); return true;
            case 0x7324aae1: Program.Copy<Scp106Teleporting>(ref r, w); return true;
            case 0x7fb0329c: Program.Copy<Scp106Teleported>(ref r, w); return true;
            case 0xcc0e3422: Program.Copy<Scp106ChangingStalk>(ref r, w); return true;
            case 0x565ed8bd: Program.Copy<Scp106ChangedStalk>(ref r, w); return true;
            case 0xeb9cba27: Program.Copy<Scp106UsingAtlas>(ref r, w); return true;
            case 0xd750a3e7: Program.Copy<Scp106UsedAtlas>(ref r, w); return true;
            case 0xc25dccb7: Program.Copy<Scp173AddingObserver>(ref r, w); return true;
            case 0x465d306a: Program.Copy<Scp173AddedObserver>(ref r, w); return true;
            case 0xdeb96178: Program.Copy<Scp173RemovedObserver>(ref r, w); return true;
            case 0x43843ec6: Program.Copy<Scp173ChangingSpeed>(ref r, w); return true;
            case 0xcd560379: Program.Copy<Scp173ChangedSpeed>(ref r, w); return true;
            case 0xf90f141b: Program.Copy<Scp173PlacingTantrum>(ref r, w); return true;
            case 0xdbc37c7c: Program.Copy<Scp173PlacedTantrum>(ref r, w); return true;
            case 0x16d6bb4d: Program.Copy<Scp173Teleporting>(ref r, w); return true;
            case 0x6d2199b0: Program.Copy<Scp173Teleported>(ref r, w); return true;
            case 0xa60f8bf0: Program.Copy<Scp173Snapping>(ref r, w); return true;
            case 0xcbe1b157: Program.Copy<Scp173Snapped>(ref r, w); return true;
            case 0xb9027d95: Program.Copy<Scp939Attacking>(ref r, w); return true;
            case 0x4e1d5b40: Program.Copy<Scp939Attacked>(ref r, w); return true;
            case 0x25b95e4e: Program.Copy<Scp939Lunging>(ref r, w); return true;
            case 0xbe748f34: Program.Copy<Scp939Lunged>(ref r, w); return true;
            case 0xef737518: Program.Copy<Scp939Focused>(ref r, w); return true;
            case 0xf34a81b3: Program.Copy<Scp939PlacingCloud>(ref r, w); return true;
            case 0xbc266d10: Program.Copy<Scp939PlacedCloud>(ref r, w); return true;
            case 0x027f79f8: Program.Copy<Scp3114Disguising>(ref r, w); return true;
            case 0x4ba7d79f: Program.Copy<Scp3114Disguised>(ref r, w); return true;
            case 0x01e8c488: Program.Copy<Scp3114Revealing>(ref r, w); return true;
            case 0x7b9a8ed5: Program.Copy<Scp3114Revealed>(ref r, w); return true;
            case 0xbaaa9517: Program.Copy<Scp3114Strangling>(ref r, w); return true;
            case 0xc929eabe: Program.Copy<Scp3114Strangled>(ref r, w); return true;
            case 0xddcca847: Program.Copy<Scp3114Released>(ref r, w); return true;
            case 0xa9f087f3: Program.Copy<Scp3114Danced>(ref r, w); return true;
            case 0x4e9e5849: Program.Copy<Scp127GainingExperience>(ref r, w); return true;
            case 0x572f917c: Program.Copy<Scp127GainedExperience>(ref r, w); return true;
            case 0xe216cc0c: Program.Copy<Scp127LevelingUp>(ref r, w); return true;
            case 0x32658933: Program.Copy<Scp127LeveledUp>(ref r, w); return true;
            default: return false;
        }
    }
    public static bool Call(uint id, ref Reader r, Writer w)
    {
        switch (id)
        {
            case 0x723b9283:
            {
                var self = new Player(r.UInt()); var answer = self.IsOnline; w.Bool(answer);
                return true;
            }
            case 0x41a00e66:
            {
                var self = new Player(r.UInt()); var answer = self.IsDummy; w.Bool(answer);
                return true;
            }
            case 0x730322bc:
            {
                var self = new Player(r.UInt()); var answer = self.IsVerified; w.Bool(answer);
                return true;
            }
            case 0x3ad122bc:
            {
                var self = new Player(r.UInt()); var answer = self.Nickname; w.Text(answer);
                return true;
            }
            case 0x360d5031:
            {
                var self = new Player(r.UInt()); var answer = self.DisplayName; { if (answer is { } v0) { w.Bool(true); w.Text(v0); } else { w.Bool(false); } }
                return true;
            }
            case 0x0acabf7e:
            {
                var self = new Player(r.UInt()); var a0 = (r.Bool() ? r.Text() : (string?)null); self.DisplayName = a0;
                return true;
            }
            case 0xe91d1899:
            {
                var self = new Player(r.UInt()); var answer = self.UserId; w.Text(answer);
                return true;
            }
            case 0x588c1d80:
            {
                var self = new Player(r.UInt()); var answer = self.PlayerId; w.Int(answer);
                return true;
            }
            case 0x2431a50a:
            {
                var self = new Player(r.UInt()); var answer = self.IpAddress; w.Text(answer);
                return true;
            }
            case 0x04c25a01:
            {
                var self = new Player(r.UInt()); var answer = self.Ping; w.UInt((uint)answer);
                return true;
            }
            case 0x6a820592:
            {
                var self = new Player(r.UInt()); var answer = self.DoNotTrack; w.Bool(answer);
                return true;
            }
            case 0xe480f7f5:
            {
                var self = new Player(r.UInt()); var answer = self.IsNorthwoodStaff; w.Bool(answer);
                return true;
            }
            case 0x3ab7513c:
            {
                var self = new Player(r.UInt()); var answer = self.Role; w.UInt((uint)((int)answer + 1));
                return true;
            }
            case 0xaa472697:
            {
                var self = new Player(r.UInt()); var answer = self.LifeId; w.Int(answer);
                return true;
            }
            case 0x3842449d:
            {
                var self = new Player(r.UInt()); var answer = self.UnitName; { if (answer is { } v0) { w.Bool(true); w.Text(v0); } else { w.Bool(false); } }
                return true;
            }
            case 0x12db5b64:
            {
                var self = new Player(r.UInt()); var answer = self.RoleReason; w.UInt((uint)answer);
                return true;
            }
            case 0xb91ea181:
            {
                var self = new Player(r.UInt()); var a0 = (RoleTypeId)((int)r.UInt() - 1); var a1 = (RoleChangeReason)r.UInt(); var a2 = (SpawnFlags)r.Byte(); self.SetRole(a0, a1, a2);
                return true;
            }
            case 0xb90af0e2:
            {
                var self = new Player(r.UInt()); var answer = self.Health; w.Float(answer);
                return true;
            }
            case 0xbf8b5b09:
            {
                var self = new Player(r.UInt()); var a0 = r.Float(); self.Health = a0;
                return true;
            }
            case 0x167c2153:
            {
                var self = new Player(r.UInt()); var answer = self.MaxHealth; w.Float(answer);
                return true;
            }
            case 0x4aba50ae:
            {
                var self = new Player(r.UInt()); var a0 = r.Float(); self.MaxHealth = a0;
                return true;
            }
            case 0x5b9308a0:
            {
                var self = new Player(r.UInt()); var a0 = r.Float(); self.Heal(a0);
                return true;
            }
            case 0xc0c8d283:
            {
                var self = new Player(r.UInt()); var a0 = r.Float(); var a1 = r.Float(); self.Regenerate(a0, a1);
                return true;
            }
            case 0xff8982b1:
            {
                var self = new Player(r.UInt()); var answer = self.ArtificialHealth; w.Float(answer);
                return true;
            }
            case 0xf456e8a6:
            {
                var self = new Player(r.UInt()); var answer = self.MaxArtificialHealth; w.Float(answer);
                return true;
            }
            case 0xcc143b5d:
            {
                var self = new Player(r.UInt()); var a0 = r.Float(); var a1 = r.Float(); var a2 = r.Float(); var a3 = r.Float(); var a4 = r.Float(); var a5 = r.Bool(); self.AddArtificialHealth(a0, a1, a2, a3, a4, a5);
                return true;
            }
            case 0x146f99e4:
            {
                var self = new Player(r.UInt()); self.ClearArtificialHealth();
                return true;
            }
            case 0x63de6ecd:
            {
                var self = new Player(r.UInt()); var answer = self.HumeShield; w.Float(answer);
                return true;
            }
            case 0x6032cf92:
            {
                var self = new Player(r.UInt()); var a0 = r.Float(); self.HumeShield = a0;
                return true;
            }
            case 0xea8caee2:
            {
                var self = new Player(r.UInt()); var answer = self.MaxHumeShield; w.Float(answer);
                return true;
            }
            case 0xb49faf83:
            {
                var self = new Player(r.UInt()); var answer = self.Stamina; w.Float(answer);
                return true;
            }
            case 0xef58b280:
            {
                var self = new Player(r.UInt()); var a0 = r.Float(); self.Stamina = a0;
                return true;
            }
            case 0x849616d6:
            {
                var self = new Player(r.UInt()); var a0 = r.Float(); var a1 = r.Text(); self.Damage(a0, a1);
                return true;
            }
            case 0xb6161f92:
            {
                var self = new Player(r.UInt()); var a0 = new Player(r.UInt()); var a1 = r.Float(); self.DamageBy(a0, a1);
                return true;
            }
            case 0xda51e264:
            {
                var self = new Player(r.UInt()); var a0 = r.Text(); self.Kill(a0);
                return true;
            }
            case 0xb1db6a11:
            {
                var self = new Player(r.UInt()); self.Vaporize();
                return true;
            }
            case 0x022c2ee9:
            {
                var self = new Player(r.UInt()); var answer = self.Position; w.Vector3(answer);
                return true;
            }
            case 0x7d06bdbf:
            {
                var self = new Player(r.UInt()); var a0 = r.Vector3(); self.Teleport(a0);
                return true;
            }
            case 0xd693d6a5:
            {
                var self = new Player(r.UInt()); var answer = self.Look; w.Look(answer);
                return true;
            }
            case 0x7f9dec90:
            {
                var self = new Player(r.UInt()); var a0 = r.Look(); self.Look = a0;
                return true;
            }
            case 0x60676565:
            {
                var self = new Player(r.UInt()); var answer = self.Velocity; w.Vector3(answer);
                return true;
            }
            case 0xd1b98087:
            {
                var self = new Player(r.UInt()); var answer = self.EyePosition; w.Vector3(answer);
                return true;
            }
            case 0x65296af6:
            {
                var self = new Player(r.UInt()); var answer = self.Movement; w.UInt((uint)answer);
                return true;
            }
            case 0x7df58062:
            {
                var self = new Player(r.UInt()); var a0 = r.Float(); self.Jump(a0);
                return true;
            }
            case 0x61b3c01c:
            {
                var self = new Player(r.UInt()); var answer = self.Gravity; w.Vector3(answer);
                return true;
            }
            case 0x12b9e6f1:
            {
                var self = new Player(r.UInt()); var a0 = r.Vector3(); self.Gravity = a0;
                return true;
            }
            case 0xfca7cfdc:
            {
                var self = new Player(r.UInt()); var answer = self.Scale; w.Vector3(answer);
                return true;
            }
            case 0x16c60419:
            {
                var self = new Player(r.UInt()); var a0 = r.Vector3(); self.Scale = a0;
                return true;
            }
            case 0x41bf0eb4:
            {
                var self = new Player(r.UInt()); var answer = self.Room; { if (answer is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } }
                return true;
            }
            case 0x92844e06:
            {
                var self = new Player(r.UInt()); var answer = self.Elevator; { if (answer is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } }
                return true;
            }
            case 0xa2e9a3ba:
            {
                var self = new Player(r.UInt()); var answer = self.Items; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0x477e9cf8:
            {
                var self = new Player(r.UInt()); var answer = self.HeldItem; { if (answer is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } }
                return true;
            }
            case 0x6cdd4520:
            {
                var self = new Player(r.UInt()); var a0 = (r.Bool() ? new Item(r.UInt()) : (Item?)null); self.Hold(a0);
                return true;
            }
            case 0x11db265d:
            {
                var self = new Player(r.UInt()); var a0 = (int)r.UInt(); var a1 = (ItemType)((int)r.UInt() - 1); self.Give(a0, a1);
                return true;
            }
            case 0x88667e40:
            {
                var self = new Player(r.UInt()); var a0 = (ItemType)((int)r.UInt() - 1); var answer = self.GetAmmo(a0); w.UInt((uint)Math.Clamp(answer, 0, 0xffff));
                return true;
            }
            case 0x175bcdaf:
            {
                var self = new Player(r.UInt()); var a0 = (ItemType)((int)r.UInt() - 1); var a1 = (int)r.UInt(); self.SetAmmo(a0, a1);
                return true;
            }
            case 0x693e97e0:
            {
                var self = new Player(r.UInt()); var a0 = (ItemType)((int)r.UInt() - 1); var a1 = (int)r.UInt(); self.AddAmmo(a0, a1);
                return true;
            }
            case 0x37a2aea2:
            {
                var self = new Player(r.UInt()); var a0 = (ItemType)((int)r.UInt() - 1); var a1 = (int)r.UInt(); self.DropAmmo(a0, a1);
                return true;
            }
            case 0x1d650283:
            {
                var self = new Player(r.UInt()); var a0 = (Candy)r.UInt(); self.GiveCandy(a0);
                return true;
            }
            case 0x85a03b26:
            {
                var self = new Player(r.UInt()); self.DropEverything();
                return true;
            }
            case 0x718f56fb:
            {
                var self = new Player(r.UInt()); self.ClearItems();
                return true;
            }
            case 0x0c97f3dd:
            {
                var self = new Player(r.UInt()); self.ClearAmmo();
                return true;
            }
            case 0x51380fb6:
            {
                var self = new Player(r.UInt()); var a0 = (Effect)r.UInt(); var answer = self.GetEffect(a0); w.Byte((byte)Math.Clamp(answer, 0, 0xff));
                return true;
            }
            case 0x94ec0eba:
            {
                var self = new Player(r.UInt()); var a0 = (Effect)r.UInt(); var answer = self.GetEffectTimeLeft(a0); w.Float(answer);
                return true;
            }
            case 0x64b99d84:
            {
                var self = new Player(r.UInt()); var answer = self.Effects; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt((uint)v0.Item1); w.Byte((byte)Math.Clamp(v0.Item2, 0, 0xff)); }
                return true;
            }
            case 0x69660cf9:
            {
                var self = new Player(r.UInt()); var a0 = (Effect)r.UInt(); var a1 = (int)r.Byte(); var a2 = r.Float(); self.EnableEffect(a0, a1, a2);
                return true;
            }
            case 0x9b4f2a1c:
            {
                var self = new Player(r.UInt()); var a0 = (Effect)r.UInt(); self.DisableEffect(a0);
                return true;
            }
            case 0xf9356aad:
            {
                var self = new Player(r.UInt()); self.ClearEffects();
                return true;
            }
            case 0xa893e3e9:
            {
                var self = new Player(r.UInt()); var a0 = r.Text(); var a1 = (int)r.UInt(); var a2 = r.Bool(); self.Broadcast(a0, a1, a2);
                return true;
            }
            case 0xcbf12af7:
            {
                var self = new Player(r.UInt()); self.ClearBroadcasts();
                return true;
            }
            case 0x488b3b3c:
            {
                var self = new Player(r.UInt()); var a0 = r.Text(); var a1 = r.Float(); self.Hint(a0, a1);
                return true;
            }
            case 0xe8288d82:
            {
                var self = new Player(r.UInt()); var a0 = r.Text(); var a1 = r.Text(); self.ConsoleMessage(a0, a1);
                return true;
            }
            case 0x21d55899:
            {
                var self = new Player(r.UInt()); var a0 = r.Text(); var a1 = r.Bool(); self.AdminMessage(a0, a1);
                return true;
            }
            case 0x9f945809:
            {
                var self = new Player(r.UInt()); var a0 = r.Float(); self.Hitmarker(a0);
                return true;
            }
            case 0xb6650572:
            {
                var self = new Player(r.UInt()); var a0 = r.Text(); self.Kick(a0);
                return true;
            }
            case 0x2f81dc3c:
            {
                var self = new Player(r.UInt()); var a0 = (long)r.ULong(); var a1 = r.Text(); self.Ban(a0, a1);
                return true;
            }
            case 0x653f80aa:
            {
                var self = new Player(r.UInt()); var a0 = r.Text(); self.Disconnect(a0);
                return true;
            }
            case 0x70f8827d:
            {
                var self = new Player(r.UInt()); var a0 = (int)r.UInt(); self.Redirect(a0);
                return true;
            }
            case 0xbe3772df:
            {
                var self = new Player(r.UInt()); var a0 = r.Float(); self.Reconnect(a0);
                return true;
            }
            case 0x0016fb85:
            {
                var self = new Player(r.UInt()); var answer = self.IsMuted; w.Bool(answer);
                return true;
            }
            case 0x4a87c957:
            {
                var self = new Player(r.UInt()); var answer = self.IsIntercomMuted; w.Bool(answer);
                return true;
            }
            case 0xd26c7929:
            {
                var self = new Player(r.UInt()); var a0 = r.Bool(); var a1 = r.Bool(); self.SetMuted(a0, a1);
                return true;
            }
            case 0x7b4da367:
            {
                var self = new Player(r.UInt()); var a0 = r.Bool(); var a1 = r.Bool(); self.SetIntercomMuted(a0, a1);
                return true;
            }
            case 0xd3bf28b6:
            {
                var self = new Player(r.UInt()); var answer = self.IsSpeaking; w.Bool(answer);
                return true;
            }
            case 0xea4acbdc:
            {
                var self = new Player(r.UInt()); var a0 = r.Bool(); self.SetGlobalVoice(a0);
                return true;
            }
            case 0x1eaa7309:
            {
                var self = new Player(r.UInt()); var answer = self.IsCuffed; w.Bool(answer);
                return true;
            }
            case 0x5c7570ae:
            {
                var self = new Player(r.UInt()); var answer = self.CuffedBy; { if (answer is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } }
                return true;
            }
            case 0x28eddced:
            {
                var self = new Player(r.UInt()); var a0 = (r.Bool() ? new Player(r.UInt()) : (Player?)null); self.Cuff(a0);
                return true;
            }
            case 0x60ac625e:
            {
                var self = new Player(r.UInt()); self.Uncuff();
                return true;
            }
            case 0x3cc65a71:
            {
                var self = new Player(r.UInt()); var answer = self.GodMode; w.Bool(answer);
                return true;
            }
            case 0x2c2c1356:
            {
                var self = new Player(r.UInt()); var a0 = r.Bool(); self.GodMode = a0;
                return true;
            }
            case 0x5b47ebb3:
            {
                var self = new Player(r.UInt()); var answer = self.BypassMode; w.Bool(answer);
                return true;
            }
            case 0x2c7b025e:
            {
                var self = new Player(r.UInt()); var a0 = r.Bool(); self.BypassMode = a0;
                return true;
            }
            case 0x2dfc6dc3:
            {
                var self = new Player(r.UInt()); var answer = self.CanNoclip; w.Bool(answer);
                return true;
            }
            case 0x9cc0cc40:
            {
                var self = new Player(r.UInt()); var a0 = r.Bool(); self.CanNoclip = a0;
                return true;
            }
            case 0x9171b319:
            {
                var self = new Player(r.UInt()); var answer = self.IsNoclipping; w.Bool(answer);
                return true;
            }
            case 0x9031b6c8:
            {
                var self = new Player(r.UInt()); var answer = self.Overwatch; w.Bool(answer);
                return true;
            }
            case 0xa261a827:
            {
                var self = new Player(r.UInt()); var a0 = r.Bool(); self.Overwatch = a0;
                return true;
            }
            case 0xf50abb15:
            {
                var self = new Player(r.UInt()); var answer = self.CanBeSpectated; w.Bool(answer);
                return true;
            }
            case 0x9dd59639:
            {
                var self = new Player(r.UInt()); var a0 = r.Bool(); self.CanBeSpectated = a0;
                return true;
            }
            case 0x15c217f9:
            {
                var self = new Player(r.UInt()); var answer = self.Spectating; { if (answer is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } }
                return true;
            }
            case 0x9be41a46:
            {
                var self = new Player(r.UInt()); var answer = self.Group; { if (answer is { } v0) { w.Bool(true); w.Text(v0); } else { w.Bool(false); } }
                return true;
            }
            case 0xff9a8929:
            {
                var self = new Player(r.UInt()); var a0 = (r.Bool() ? r.Text() : (string?)null); self.Group = a0;
                return true;
            }
            case 0xf89511b0:
            {
                var self = new Player(r.UInt()); var answer = self.Badge; { if (answer is { } v0) { w.Bool(true); w.Text(v0.Item1); w.Text(v0.Item2); } else { w.Bool(false); } }
                return true;
            }
            case 0x15eff823:
            {
                var self = new Player(r.UInt()); var a0 = r.Text(); var a1 = r.Text(); self.SetBadge(a0, a1);
                return true;
            }
            case 0xbc702924:
            {
                var self = new Player(r.UInt()); var a0 = (Permission)r.UInt(); var answer = self.HasAdminPermission(a0); w.Bool(answer);
                return true;
            }
            case 0xe126f94a:
            {
                var self = new Player(r.UInt()); var a0 = r.Text(); var answer = self.HasPermission(a0); w.Bool(answer);
                return true;
            }
            case 0x2c653acd:
            {
                var self = new Player(r.UInt()); var answer = self.CustomInfo; { if (answer is { } v0) { w.Bool(true); w.Text(v0); } else { w.Bool(false); } }
                return true;
            }
            case 0xcab2f944:
            {
                var self = new Player(r.UInt()); var a0 = (r.Bool() ? r.Text() : (string?)null); self.CustomInfo = a0;
                return true;
            }
            case 0xc244498c:
            {
                var self = new Player(r.UInt()); var answer = self.InfoArea; w.UInt((uint)answer);
                return true;
            }
            case 0xa26f07f5:
            {
                var self = new Player(r.UInt()); var a0 = (InfoArea)r.UInt(); self.InfoArea = a0;
                return true;
            }
            case 0x02c76702:
            {
                var self = new Player(r.UInt()); var a0 = (Emotion)r.UInt(); self.SetEmotion(a0);
                return true;
            }
            case 0xc3a36c50:
            {
                var self = new Player(r.UInt()); var a0 = (Achievement)r.UInt(); self.GrantAchievement(a0);
                return true;
            }
            case 0xf0ec164f:
            {
                var self = new Player(r.UInt()); var a0 = r.List(static (ref Reader r) => Setting.Read(ref r)); self.SendSettings(a0);
                return true;
            }
            case 0x6cb79df3:
            {
                var self = new Player(r.UInt()); var a0 = (int)r.UInt(); var a1 = r.Bytes(); self.SendRaw(a0, a1);
                return true;
            }
            case 0x993c7d10:
            {
                var self = new Player(r.UInt()); var a0 = r.Look(); self.DummyLook(a0);
                return true;
            }
            case 0x1620e655:
            {
                var self = new Player(r.UInt()); var a0 = r.Float(); var a1 = r.Float(); self.DummyWalk(a0, a1);
                return true;
            }
            case 0x916b1061:
            {
                var self = new Player(r.UInt()); var a0 = r.Text(); self.DummyAction(a0);
                return true;
            }
            case 0x19e2e8c0:
            {
                var self = new Player(r.UInt()); var answer = self.DummyActions; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.Text(v0); }
                return true;
            }
            case 0xb497803f:
            {
                var self = new Item(r.UInt()); var answer = self.Exists; w.Bool(answer);
                return true;
            }
            case 0x469887de:
            {
                var self = new Item(r.UInt()); var answer = self.Kind; w.UInt((uint)((int)answer + 1));
                return true;
            }
            case 0xba5ccdc4:
            {
                var self = new Item(r.UInt()); var answer = self.Owner; { if (answer is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } }
                return true;
            }
            case 0x6e3d41b9:
            {
                var self = new Item(r.UInt()); var answer = self.IsHeld; w.Bool(answer);
                return true;
            }
            case 0xe96f23e3:
            {
                var self = new Item(r.UInt()); self.Remove();
                return true;
            }
            case 0x31066b6a:
            {
                var self = new Item(r.UInt()); self.Drop();
                return true;
            }
            case 0x46b30adb:
            {
                var self = new Item(r.UInt()); var answer = self.Magazine; w.UInt((uint)Math.Clamp(answer, 0, 0xffff));
                return true;
            }
            case 0x1b878f1c:
            {
                var self = new Item(r.UInt()); var a0 = (int)r.UInt(); self.Magazine = a0;
                return true;
            }
            case 0xaf4785d7:
            {
                var self = new Item(r.UInt()); var answer = self.MagazineSize; w.UInt((uint)Math.Clamp(answer, 0, 0xffff));
                return true;
            }
            case 0x098a0404:
            {
                var self = new Item(r.UInt()); var answer = self.Chambered; w.UInt((uint)Math.Clamp(answer, 0, 0xffff));
                return true;
            }
            case 0xfef0e061:
            {
                var self = new Item(r.UInt()); var answer = self.Attachments; w.UInt((uint)answer);
                return true;
            }
            case 0x77db15f4:
            {
                var self = new Item(r.UInt()); var a0 = (int)r.UInt(); self.Attachments = a0;
                return true;
            }
            case 0xc96995bf:
            {
                var self = new Item(r.UInt()); var answer = self.Battery; w.Byte((byte)Math.Clamp(answer, 0, 0xff));
                return true;
            }
            case 0x2132ef48:
            {
                var self = new Item(r.UInt()); var a0 = (int)r.Byte(); self.Battery = a0;
                return true;
            }
            case 0x899fbf7e:
            {
                var self = new Item(r.UInt()); var answer = self.Energy; w.Float(answer);
                return true;
            }
            case 0x1a793865:
            {
                var self = new Item(r.UInt()); var a0 = r.Float(); self.Energy = a0;
                return true;
            }
            case 0x9f47aea9:
            {
                var self = new Item(r.UInt()); var answer = self.Candies; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt((uint)v0); }
                return true;
            }
            case 0x6e1d7c72:
            {
                var self = new Item(r.UInt()); var a0 = r.List(static (ref Reader r) => (Candy)r.UInt()); self.Candies = a0;
                return true;
            }
            case 0xda685687:
            {
                var self = new Item(r.UInt()); var answer = self.KeycardPermissions; w.UInt((uint)answer);
                return true;
            }
            case 0xc3cc9075:
            {
                var self = new Item(r.UInt()); var answer = self.Penetration; w.Float(answer);
                return true;
            }
            case 0x5d251b12:
            {
                var self = new Pickup(r.UInt()); var answer = self.Exists; w.Bool(answer);
                return true;
            }
            case 0xa82c1243:
            {
                var self = new Pickup(r.UInt()); var answer = self.Kind; w.UInt((uint)((int)answer + 1));
                return true;
            }
            case 0x1cb8cbbe:
            {
                var self = new Pickup(r.UInt()); var answer = self.Item; w.UInt(answer.Id);
                return true;
            }
            case 0x1632ba16:
            {
                var self = new Pickup(r.UInt()); var answer = self.Position; w.Vector3(answer);
                return true;
            }
            case 0xb89a4bf5:
            {
                var self = new Pickup(r.UInt()); var a0 = r.Vector3(); self.Position = a0;
                return true;
            }
            case 0xb139906f:
            {
                var self = new Pickup(r.UInt()); var answer = self.Rotation; w.Quaternion(answer);
                return true;
            }
            case 0x5f024a3a:
            {
                var self = new Pickup(r.UInt()); var a0 = r.Quaternion(); self.Rotation = a0;
                return true;
            }
            case 0x2fecb46e:
            {
                var self = new Pickup(r.UInt()); var a0 = r.Vector3(); var a1 = r.Vector3(); self.SetVelocity(a0, a1);
                return true;
            }
            case 0x91053edb:
            {
                var self = new Pickup(r.UInt()); var answer = self.PreviousOwner; { if (answer is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } }
                return true;
            }
            case 0x5302f14b:
            {
                var self = new Pickup(r.UInt()); var answer = self.IsLocked; w.Bool(answer);
                return true;
            }
            case 0xac0eb84d:
            {
                var self = new Pickup(r.UInt()); var a0 = r.Bool(); self.IsLocked = a0;
                return true;
            }
            case 0xeb8c2b62:
            {
                var self = new Pickup(r.UInt()); var answer = self.IsInUse; w.Bool(answer);
                return true;
            }
            case 0x37f0e977:
            {
                var self = new Pickup(r.UInt()); var answer = self.IsLive; w.Bool(answer);
                return true;
            }
            case 0x8e08ebdd:
            {
                var self = new Pickup(r.UInt()); self.Shatter();
                return true;
            }
            case 0x0036c63c:
            {
                var self = new Pickup(r.UInt()); var answer = self.Ammo; w.UInt((uint)Math.Clamp(answer, 0, 0xffff));
                return true;
            }
            case 0x74d7c645:
            {
                var self = new Pickup(r.UInt()); var a0 = (int)r.UInt(); self.Ammo = a0;
                return true;
            }
            case 0x1ec9dcfe:
            {
                var self = new Pickup(r.UInt()); self.Destroy();
                return true;
            }
            case 0xbb20f95e:
            {
                var self = new Door(r.UInt()); var answer = self.Exists; w.Bool(answer);
                return true;
            }
            case 0xf6e1d5d9:
            {
                var self = new Door(r.UInt()); var answer = self.Name; { if (answer is { } v0) { w.Bool(true); w.Text(v0); } else { w.Bool(false); } }
                return true;
            }
            case 0x98afbf8a:
            {
                var self = new Door(r.UInt()); var answer = self.Kind; w.UInt((uint)answer);
                return true;
            }
            case 0xce589b3a:
            {
                var self = new Door(r.UInt()); var answer = self.Position; w.Vector3(answer);
                return true;
            }
            case 0x42a72485:
            {
                var self = new Door(r.UInt()); var answer = self.Rooms; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0x34ca2ccb:
            {
                var self = new Door(r.UInt()); var answer = self.Zone; w.UInt((uint)answer);
                return true;
            }
            case 0x3eabac71:
            {
                var self = new Door(r.UInt()); var answer = self.IsOpen; w.Bool(answer);
                return true;
            }
            case 0x06bdf14b:
            {
                var self = new Door(r.UInt()); var a0 = r.Bool(); self.IsOpen = a0;
                return true;
            }
            case 0x28cf78b0:
            {
                var self = new Door(r.UInt()); var answer = self.Openness; w.Float(answer);
                return true;
            }
            case 0xa7d114ef:
            {
                var self = new Door(r.UInt()); var answer = self.Locks; w.UInt((uint)answer);
                return true;
            }
            case 0x530f5bc7:
            {
                var self = new Door(r.UInt()); var answer = self.CanInteract; w.Bool(answer);
                return true;
            }
            case 0xc047421e:
            {
                var self = new Door(r.UInt()); var a0 = (DoorLock)r.UInt(); self.Lock(a0);
                return true;
            }
            case 0x93c720ef:
            {
                var self = new Door(r.UInt()); var a0 = (DoorLock)r.UInt(); self.Unlock(a0);
                return true;
            }
            case 0xbbcf56b4:
            {
                var self = new Door(r.UInt()); var answer = self.Permissions; w.UInt((uint)answer);
                return true;
            }
            case 0xcf1dd572:
            {
                var self = new Door(r.UInt()); var answer = self.NeedsAllPermissions; w.Bool(answer);
                return true;
            }
            case 0x1489bcb7:
            {
                var self = new Door(r.UInt()); var a0 = (DoorPermissions)r.UInt(); var a1 = r.Bool(); self.SetPermissions(a0, a1);
                return true;
            }
            case 0xe757bda7:
            {
                var self = new Door(r.UInt()); var answer = self.Health; w.Float(answer);
                return true;
            }
            case 0x327ab482:
            {
                var self = new Door(r.UInt()); var a0 = r.Float(); self.Health = a0;
                return true;
            }
            case 0xd29b24ca:
            {
                var self = new Door(r.UInt()); var answer = self.IsDestroyed; w.Bool(answer);
                return true;
            }
            case 0xebb951fa:
            {
                var self = new Door(r.UInt()); self.Destroy();
                return true;
            }
            case 0xd3cf0167:
            {
                var self = new Door(r.UInt()); self.Repair();
                return true;
            }
            case 0xa50b560d:
            {
                var self = new Door(r.UInt()); self.Pry();
                return true;
            }
            case 0x41d0b1a4:
            {
                var self = new Door(r.UInt()); self.PlayDenied();
                return true;
            }
            case 0xc28db1b0:
            {
                var self = new Elevator(r.UInt()); var answer = self.Exists; w.Bool(answer);
                return true;
            }
            case 0x4b67d5be:
            {
                var self = new Elevator(r.UInt()); var answer = self.Group; w.UInt((uint)answer);
                return true;
            }
            case 0x3b34b5d4:
            {
                var self = new Elevator(r.UInt()); var answer = self.Position; w.Vector3(answer);
                return true;
            }
            case 0xe77f34f2:
            {
                var self = new Elevator(r.UInt()); var answer = self.Level; w.UInt((uint)answer);
                return true;
            }
            case 0xabec390b:
            {
                var self = new Elevator(r.UInt()); var answer = self.Levels; w.UInt((uint)answer);
                return true;
            }
            case 0x314bbb66:
            {
                var self = new Elevator(r.UInt()); var answer = self.Sequence; w.UInt((uint)answer);
                return true;
            }
            case 0x59b82d74:
            {
                var self = new Elevator(r.UInt()); var answer = self.IsReady; w.Bool(answer);
                return true;
            }
            case 0xb3dc9070:
            {
                var self = new Elevator(r.UInt()); var a0 = (int)r.UInt(); self.Send(a0);
                return true;
            }
            case 0xec455b41:
            {
                var self = new Elevator(r.UInt()); var answer = self.Locks; w.UInt((uint)answer);
                return true;
            }
            case 0x0f6ae06c:
            {
                var self = new Elevator(r.UInt()); var a0 = (DoorLock)r.UInt(); self.Lock(a0);
                return true;
            }
            case 0x9a71dc21:
            {
                var self = new Elevator(r.UInt()); var a0 = (DoorLock)r.UInt(); self.Unlock(a0);
                return true;
            }
            case 0x3103cc1b:
            {
                var self = new Room(r.UInt()); var answer = self.Exists; w.Bool(answer);
                return true;
            }
            case 0x8127ebd4:
            {
                var self = new Room(r.UInt()); var answer = self.Name; w.UInt((uint)answer);
                return true;
            }
            case 0xf286d0be:
            {
                var self = new Room(r.UInt()); var answer = self.Shape; w.UInt((uint)answer);
                return true;
            }
            case 0xd67b2ff6:
            {
                var self = new Room(r.UInt()); var answer = self.Zone; w.UInt((uint)answer);
                return true;
            }
            case 0x8df02427:
            {
                var self = new Room(r.UInt()); var answer = self.Position; w.Vector3(answer);
                return true;
            }
            case 0x48746b26:
            {
                var self = new Room(r.UInt()); var answer = self.Rotation; w.Quaternion(answer);
                return true;
            }
            case 0xa8723f06:
            {
                var self = new Room(r.UInt()); var answer = self.Doors; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0x4f06f172:
            {
                var self = new Room(r.UInt()); var answer = self.IsDark; w.Bool(answer);
                return true;
            }
            case 0x8a53d7c8:
            {
                var self = new Room(r.UInt()); var a0 = r.Float(); self.BlackOut(a0);
                return true;
            }
            case 0x42a7f830:
            {
                var self = new Room(r.UInt()); var a0 = (r.Bool() ? r.Color() : (Color?)null); self.SetLightColor(a0);
                return true;
            }
            case 0x58708073:
            {
                var self = new Generator(r.UInt()); var answer = self.Exists; w.Bool(answer);
                return true;
            }
            case 0x604b059f:
            {
                var self = new Generator(r.UInt()); var answer = self.Position; w.Vector3(answer);
                return true;
            }
            case 0xd0e6952e:
            {
                var self = new Generator(r.UInt()); var answer = self.Room; { if (answer is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } }
                return true;
            }
            case 0x5fec3377:
            {
                var self = new Generator(r.UInt()); var answer = self.IsUnlocked; w.Bool(answer);
                return true;
            }
            case 0xe0fce15f:
            {
                var self = new Generator(r.UInt()); var a0 = r.Bool(); self.IsUnlocked = a0;
                return true;
            }
            case 0xf09c65e6:
            {
                var self = new Generator(r.UInt()); var answer = self.IsOpen; w.Bool(answer);
                return true;
            }
            case 0x506c5d4c:
            {
                var self = new Generator(r.UInt()); var a0 = r.Bool(); self.IsOpen = a0;
                return true;
            }
            case 0x3779a784:
            {
                var self = new Generator(r.UInt()); var answer = self.IsActivating; w.Bool(answer);
                return true;
            }
            case 0xdb1946c6:
            {
                var self = new Generator(r.UInt()); var a0 = r.Bool(); self.IsActivating = a0;
                return true;
            }
            case 0x8745ee25:
            {
                var self = new Generator(r.UInt()); var answer = self.IsEngaged; w.Bool(answer);
                return true;
            }
            case 0xa013f0c0:
            {
                var self = new Generator(r.UInt()); self.Engage();
                return true;
            }
            case 0x119e7b33:
            {
                var self = new Generator(r.UInt()); var answer = self.TimeLeft; w.Float(answer);
                return true;
            }
            case 0xe876014c:
            {
                var self = new Generator(r.UInt()); var a0 = r.Float(); self.TimeLeft = a0;
                return true;
            }
            case 0x097af929:
            {
                var self = new Tesla(r.UInt()); var answer = self.Exists; w.Bool(answer);
                return true;
            }
            case 0x798cf50d:
            {
                var self = new Tesla(r.UInt()); var answer = self.Position; w.Vector3(answer);
                return true;
            }
            case 0x4469d308:
            {
                var self = new Tesla(r.UInt()); var answer = self.Room; { if (answer is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } }
                return true;
            }
            case 0x4ca65112:
            {
                var self = new Tesla(r.UInt()); var answer = self.IsShocking; w.Bool(answer);
                return true;
            }
            case 0x51c47ff9:
            {
                var self = new Tesla(r.UInt()); self.Trigger();
                return true;
            }
            case 0x98133b36:
            {
                var self = new Tesla(r.UInt()); var a0 = r.Float(); self.Disable(a0);
                return true;
            }
            case 0x1a817c62:
            {
                var self = new Locker(r.UInt()); var answer = self.Exists; w.Bool(answer);
                return true;
            }
            case 0xd94df946:
            {
                var self = new Locker(r.UInt()); var answer = self.Position; w.Vector3(answer);
                return true;
            }
            case 0x4e727ce3:
            {
                var self = new Locker(r.UInt()); var answer = self.Room; { if (answer is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } }
                return true;
            }
            case 0xf6ee0caa:
            {
                var self = new Locker(r.UInt()); var answer = self.Kind; w.UInt((uint)answer);
                return true;
            }
            case 0x7cabecb1:
            {
                var self = new Locker(r.UInt()); var answer = self.Chambers; w.UInt((uint)answer);
                return true;
            }
            case 0x56d5130f:
            {
                var self = new Locker(r.UInt()); var a0 = (int)r.UInt(); var answer = self.IsOpen(a0); w.Bool(answer);
                return true;
            }
            case 0xb3e8482d:
            {
                var self = new Locker(r.UInt()); var a0 = (int)r.UInt(); var a1 = r.Bool(); self.SetOpen(a0, a1);
                return true;
            }
            case 0x0d5e16c5:
            {
                var self = new Locker(r.UInt()); var a0 = (int)r.UInt(); var answer = self.CanInteract(a0); w.Bool(answer);
                return true;
            }
            case 0x329a7546:
            {
                var self = new Locker(r.UInt()); var a0 = (int)r.UInt(); self.PlayDenied(a0);
                return true;
            }
            case 0x77bc41f6:
            {
                var self = new Locker(r.UInt()); var a0 = (int)r.UInt(); var answer = self.GetPermissions(a0); w.UInt((uint)answer);
                return true;
            }
            case 0x63340ac2:
            {
                var self = new Locker(r.UInt()); var a0 = (int)r.UInt(); var answer = self.GetContents(a0); w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0xcd6bf275:
            {
                var self = new Ragdoll(r.UInt()); var answer = self.Exists; w.Bool(answer);
                return true;
            }
            case 0xd0298134:
            {
                var self = new Ragdoll(r.UInt()); var answer = self.Nickname; w.Text(answer);
                return true;
            }
            case 0x4b1afe64:
            {
                var self = new Ragdoll(r.UInt()); var answer = self.Role; w.UInt((uint)((int)answer + 1));
                return true;
            }
            case 0xcb503ca1:
            {
                var self = new Ragdoll(r.UInt()); var answer = self.Position; w.Vector3(answer);
                return true;
            }
            case 0xe6885106:
            {
                var self = new Ragdoll(r.UInt()); var answer = self.Owner; { if (answer is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } }
                return true;
            }
            case 0xeb7d2a99:
            {
                var self = new Ragdoll(r.UInt()); var answer = self.Cause; w.UInt((uint)answer);
                return true;
            }
            case 0x907f555d:
            {
                var self = new Ragdoll(r.UInt()); var answer = self.Age; w.Float(answer);
                return true;
            }
            case 0x66c1bdcf:
            {
                var self = new Ragdoll(r.UInt()); self.Destroy();
                return true;
            }
            case 0x80cbe61a:
            {
                var self = new Window(r.UInt()); var answer = self.Exists; w.Bool(answer);
                return true;
            }
            case 0x70ed483e:
            {
                var self = new Window(r.UInt()); var answer = self.Position; w.Vector3(answer);
                return true;
            }
            case 0xf28e6e43:
            {
                var self = new Window(r.UInt()); var answer = self.Health; w.Float(answer);
                return true;
            }
            case 0x5c989e68:
            {
                var self = new Window(r.UInt()); var answer = self.IsBroken; w.Bool(answer);
                return true;
            }
            case 0x7ec7af48:
            {
                var self = new Window(r.UInt()); var a0 = r.Float(); self.Damage(a0);
                return true;
            }
            case 0xf3b867b7:
            {
                var self = new Camera(r.UInt()); var answer = self.Exists; w.Bool(answer);
                return true;
            }
            case 0x03a178cc:
            {
                var self = new Camera(r.UInt()); var answer = self.Label; w.Text(answer);
                return true;
            }
            case 0x50dc0a9b:
            {
                var self = new Camera(r.UInt()); var answer = self.Position; w.Vector3(answer);
                return true;
            }
            case 0x4b5509ca:
            {
                var self = new Camera(r.UInt()); var answer = self.Room; { if (answer is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } }
                return true;
            }
            case 0xeba92e06:
            {
                var self = new Camera(r.UInt()); var answer = self.Users; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0x14d721c0:
            {
                var self = new Toy(r.UInt()); var answer = self.Exists; w.Bool(answer);
                return true;
            }
            case 0x59be4ac4:
            {
                var self = new Toy(r.UInt()); var answer = self.Position; w.Vector3(answer);
                return true;
            }
            case 0x9033f03f:
            {
                var self = new Toy(r.UInt()); var a0 = r.Vector3(); self.Position = a0;
                return true;
            }
            case 0x23cb9859:
            {
                var self = new Toy(r.UInt()); var answer = self.Rotation; w.Quaternion(answer);
                return true;
            }
            case 0x9e2955b0:
            {
                var self = new Toy(r.UInt()); var a0 = r.Quaternion(); self.Rotation = a0;
                return true;
            }
            case 0x77a5e7db:
            {
                var self = new Toy(r.UInt()); var answer = self.Scale; w.Vector3(answer);
                return true;
            }
            case 0xae36e98c:
            {
                var self = new Toy(r.UInt()); var a0 = r.Vector3(); self.Scale = a0;
                return true;
            }
            case 0xc5a5d842:
            {
                var self = new Toy(r.UInt()); var a0 = (int)r.Byte(); self.SetSmoothing(a0);
                return true;
            }
            case 0x0a40b059:
            {
                var self = new Toy(r.UInt()); var answer = self.Kind; { if (answer is { } v0) { w.Bool(true); v0.Write(w); } else { w.Bool(false); } }
                return true;
            }
            case 0x5725152d:
            {
                var self = new Toy(r.UInt()); var a0 = ToyKind.Read(ref r); self.SetKind(a0);
                return true;
            }
            case 0x2f71c118:
            {
                var self = new Toy(r.UInt()); self.Destroy();
                return true;
            }
            case 0xf26fd28a:
            {
                var self = new Hazard(r.UInt()); var answer = self.Exists; w.Bool(answer);
                return true;
            }
            case 0xf6f5674e:
            {
                var self = new Hazard(r.UInt()); var answer = self.Kind; w.UInt((uint)answer);
                return true;
            }
            case 0x235daa4e:
            {
                var self = new Hazard(r.UInt()); var answer = self.Position; w.Vector3(answer);
                return true;
            }
            case 0x81e18ad3:
            {
                var self = new Hazard(r.UInt()); var answer = self.Owner; { if (answer is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } }
                return true;
            }
            case 0x073c2ff6:
            {
                var self = new Hazard(r.UInt()); self.Destroy();
                return true;
            }
            case 0x43c66633:
            {
                var answer = Server.Name; w.Text(answer);
                return true;
            }
            case 0x7b377c6a:
            {
                var answer = Server.Port; w.UInt((uint)Math.Clamp(answer, 0, 0xffff));
                return true;
            }
            case 0x16343fce:
            {
                var answer = Server.IpAddress; w.Text(answer);
                return true;
            }
            case 0xf521962c:
            {
                var answer = Server.MaxPlayers; w.UInt((uint)answer);
                return true;
            }
            case 0x660c4622:
            {
                var answer = Server.Players; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0x3989da5b:
            {
                var answer = Server.Tps; w.Float(answer);
                return true;
            }
            case 0xeb870a4b:
            {
                var answer = Server.Uptime; w.Double(answer);
                return true;
            }
            case 0x328553e9:
            {
                var answer = Server.FriendlyFire; w.Bool(answer);
                return true;
            }
            case 0x177a4fe8:
            {
                var a0 = r.Bool(); Server.FriendlyFire = a0;
                return true;
            }
            case 0x41d5ae45:
            {
                var a0 = r.Text(); Server.RunCommand(a0);
                return true;
            }
            case 0xa4f74e18:
            {
                var a0 = r.Bool(); Server.Restart(a0);
                return true;
            }
            case 0x95a4e5fb:
            {
                Server.Shutdown();
                return true;
            }
            case 0x2faf07f5:
            {
                var a0 = r.Text(); var a1 = (int)r.UInt(); var a2 = r.Bool(); Server.Broadcast(a0, a1, a2);
                return true;
            }
            case 0x19c1a833:
            {
                Server.ClearBroadcasts();
                return true;
            }
            case 0xea4972de:
            {
                var a0 = r.Text(); Server.AdminChat(a0);
                return true;
            }
            case 0xfa66406c:
            {
                var answer = Server.Bans; w.UInt((uint)answer.Count); foreach (var v0 in answer) { v0.Write(w); }
                return true;
            }
            case 0x632cd6fd:
            {
                var a0 = r.Text(); var a1 = (long)r.ULong(); var a2 = r.Text(); Server.BanUser(a0, a1, a2);
                return true;
            }
            case 0xa27060b6:
            {
                var a0 = r.Text(); var a1 = (long)r.ULong(); var a2 = r.Text(); Server.BanAddress(a0, a1, a2);
                return true;
            }
            case 0xb2c4bdfd:
            {
                var a0 = (BanKind)r.UInt(); var a1 = r.Text(); Server.Unban(a0, a1);
                return true;
            }
            case 0x81a31a42:
            {
                var a0 = r.Text(); var answer = Server.HasReservedSlot(a0); w.Bool(answer);
                return true;
            }
            case 0xa4227665:
            {
                var a0 = r.Text(); var answer = Server.IsWhitelisted(a0); w.Bool(answer);
                return true;
            }
            case 0x727ec0b8:
            {
                var a0 = (int)r.Byte(); var a1 = r.Bytes(); var a2 = (r.Bool() ? r.List(static (ref Reader r) => new Player(r.UInt())) : (List<Player>?)null); Server.SendAudio(a0, a1, a2);
                return true;
            }
            case 0xd22852a0:
            {
                var a0 = r.Text(); var a1 = r.Bytes(); Server.Publish(a0, a1);
                return true;
            }
            case 0x768c867d:
            {
                var answer = Server.NextSerial; w.UInt((uint)Math.Clamp(answer, 0, 0xffff));
                return true;
            }
            case 0xd20bae68:
            {
                var answer = Server.NextNetId; w.UInt((uint)answer);
                return true;
            }
            case 0xc60eca49:
            {
                var a0 = (int)r.Byte(); var a1 = r.Text(); Server.Log(a0, a1);
                return true;
            }
            case 0x12e7761a:
            {
                var a0 = (int)r.UInt(); var a1 = r.Text(); Server.SpawnDummy(a0, a1);
                return true;
            }
            case 0xbf3e92e3:
            {
                var a0 = r.Text(); var answer = Server.Select(a0); w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0x1b71995e:
            {
                var answer = Round.IsStarted; w.Bool(answer);
                return true;
            }
            case 0x431e35ab:
            {
                var answer = Round.IsEnded; w.Bool(answer);
                return true;
            }
            case 0x7e68a82c:
            {
                var answer = Round.Duration; w.Double(answer);
                return true;
            }
            case 0xc8813b0e:
            {
                Round.Start();
                return true;
            }
            case 0x735c4855:
            {
                Round.Restart();
                return true;
            }
            case 0xbe4b94db:
            {
                Round.End();
                return true;
            }
            case 0x00818a19:
            {
                var answer = Round.IsLocked; w.Bool(answer);
                return true;
            }
            case 0x7589633b:
            {
                var a0 = r.Bool(); Round.IsLocked = a0;
                return true;
            }
            case 0xfcbb1e58:
            {
                var answer = Round.IsLobbyLocked; w.Bool(answer);
                return true;
            }
            case 0x045f24e0:
            {
                var a0 = r.Bool(); Round.IsLobbyLocked = a0;
                return true;
            }
            case 0x229f5b89:
            {
                var answer = Round.LobbyTime; { if (answer is { } v0) { w.Bool(true); w.Int(Math.Clamp(v0, short.MinValue, short.MaxValue)); } else { w.Bool(false); } }
                return true;
            }
            case 0xccd6304d:
            {
                var answer = Round.Count; w.Int(answer);
                return true;
            }
            case 0x62c2e6f1:
            {
                var answer = Round.ExtraTargets; w.Int(answer);
                return true;
            }
            case 0x123f68f0:
            {
                var a0 = r.Int(); Round.ExtraTargets = a0;
                return true;
            }
            case 0x61cdae8a:
            {
                var answer = Round.Stats; answer.Write(w);
                return true;
            }
            case 0xfd6284af:
            {
                var answer = Map.Seed; w.Int(answer);
                return true;
            }
            case 0xf53b6041:
            {
                var answer = Map.Rooms; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0x261e0f27:
            {
                var answer = Map.Doors; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0xd67e5b1e:
            {
                var a0 = r.Text(); var answer = Map.GetDoor(a0); { if (answer is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } }
                return true;
            }
            case 0x545cade7:
            {
                var answer = Map.Elevators; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0x5484233f:
            {
                var answer = Map.Generators; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0x7c6b762b:
            {
                var answer = Map.Teslas; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0xb7c04753:
            {
                var answer = Map.Lockers; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0xd3c8da5b:
            {
                var answer = Map.Windows; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0x5e951095:
            {
                var answer = Map.Cameras; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0xb7d2d923:
            {
                var answer = Map.Pickups; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0x8c29c843:
            {
                var answer = Map.Ragdolls; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0x155679e7:
            {
                var answer = Map.Toys; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0xa7ae124b:
            {
                var answer = Map.Hazards; w.UInt((uint)answer.Count); foreach (var v0 in answer) { w.UInt(v0.Id); }
                return true;
            }
            case 0xb8a1c060:
            {
                var a0 = r.Vector3(); var answer = Map.GetRoomAt(a0); { if (answer is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } }
                return true;
            }
            case 0x4b0a9b5e:
            {
                var a0 = r.Vector3(); var a1 = r.Vector3(); var a2 = r.Float(); var answer = Map.Raycast(a0, a1, a2); { if (answer is { } v0) { w.Bool(true); v0.Write(w); } else { w.Bool(false); } }
                return true;
            }
            case 0x3baf424e:
            {
                var a0 = r.Vector3(); var a1 = r.Vector3(); var a2 = r.Float(); var a3 = (r.Bool() ? new Player(r.UInt()) : (Player?)null); var answer = Map.GetTarget(a0, a1, a2, a3); { if (answer is { } v0) { w.Bool(true); v0.Item1.Write(w); v0.Item2.Write(w); } else { w.Bool(false); } }
                return true;
            }
            case 0x30777bd3:
            {
                var a0 = (RoleTypeId)((int)r.UInt() - 1); var answer = Map.GetSpawnPoint(a0); { if (answer is { } v0) { w.Bool(true); w.Vector3(v0.Item1); w.Float(v0.Item2); } else { w.Bool(false); } }
                return true;
            }
            case 0xe5b613bb:
            {
                var a0 = (r.Bool() ? (FacilityZone)r.UInt() : (FacilityZone?)null); var a1 = r.Float(); Map.BlackOut(a0, a1);
                return true;
            }
            case 0x91b1e39b:
            {
                var a0 = (r.Bool() ? r.Color() : (Color?)null); Map.SetLightColor(a0);
                return true;
            }
            case 0x3056ff87:
            {
                var a0 = r.Vector3(); var a1 = (ExplosionKind)r.UInt(); var a2 = (r.Bool() ? new Player(r.UInt()) : (Player?)null); Map.Explode(a0, a1, a2);
                return true;
            }
            case 0x6c0e0ad0:
            {
                var a0 = r.Vector3(); Map.SpawnTantrum(a0);
                return true;
            }
            case 0xa26bc4b7:
            {
                var a0 = (int)r.UInt(); var a1 = (int)r.UInt(); var a2 = (ItemType)((int)r.UInt() - 1); var a3 = r.Vector3(); var a4 = r.Quaternion(); Map.SpawnPickup(a0, a1, a2, a3, a4);
                return true;
            }
            case 0x2ecfc0bc:
            {
                var a0 = (int)r.UInt(); var a1 = (int)r.UInt(); var a2 = (ItemType)((int)r.UInt() - 1); var a3 = r.Vector3(); var a4 = r.Vector3(); var a5 = (r.Bool() ? new Player(r.UInt()) : (Player?)null); var a6 = (r.Bool() ? r.Float() : (float?)null); Map.SpawnProjectile(a0, a1, a2, a3, a4, a5, a6);
                return true;
            }
            case 0xe14f55b8:
            {
                var a0 = (int)r.UInt(); var a1 = (RoleTypeId)((int)r.UInt() - 1); var a2 = r.Text(); var a3 = r.Vector3(); var a4 = r.Quaternion(); var a5 = r.Text(); Map.SpawnRagdoll(a0, a1, a2, a3, a4, a5);
                return true;
            }
            case 0x4b3493a7:
            {
                var a0 = (int)r.UInt(); var a1 = ToyKind.Read(ref r); var a2 = r.Vector3(); var a3 = r.Quaternion(); var a4 = r.Vector3(); Map.SpawnToy(a0, a1, a2, a3, a4);
                return true;
            }
            case 0xedca8f96:
            {
                var answer = Warhead.IsStarted; w.Bool(answer);
                return true;
            }
            case 0x3ae2df4b:
            {
                var answer = Warhead.IsDetonated; w.Bool(answer);
                return true;
            }
            case 0x8f9e7103:
            {
                var answer = Warhead.TimeLeft; { if (answer is { } v0) { w.Bool(true); w.Float(v0); } else { w.Bool(false); } }
                return true;
            }
            case 0xfcd9a88d:
            {
                var a0 = r.Float(); Warhead.SetTimeLeft(a0);
                return true;
            }
            case 0xefb09e26:
            {
                Warhead.Start();
                return true;
            }
            case 0xccb68e20:
            {
                Warhead.Stop();
                return true;
            }
            case 0x5da4a7fc:
            {
                Warhead.Detonate();
                return true;
            }
            case 0x17cde451:
            {
                var answer = Warhead.IsLocked; w.Bool(answer);
                return true;
            }
            case 0x4cb198b3:
            {
                var a0 = r.Bool(); Warhead.IsLocked = a0;
                return true;
            }
            case 0x3106a53e:
            {
                var answer = Warhead.Lever; w.Bool(answer);
                return true;
            }
            case 0x5ce2cf19:
            {
                var a0 = r.Bool(); Warhead.Lever = a0;
                return true;
            }
            case 0x5200f846:
            {
                var answer = Warhead.IsUnlocked; w.Bool(answer);
                return true;
            }
            case 0xeebf78f6:
            {
                var a0 = r.Bool(); Warhead.IsUnlocked = a0;
                return true;
            }
            case 0xbfe6da98:
            {
                var answer = Warhead.Cooldown; w.Float(answer);
                return true;
            }
            case 0xfec61b24:
            {
                Warhead.Shake();
                return true;
            }
            case 0x0ef8911e:
            {
                var answer = Decontamination.State; w.UInt((uint)answer);
                return true;
            }
            case 0xceb3ddf5:
            {
                var answer = Decontamination.Elapsed; w.Double(answer);
                return true;
            }
            case 0xd96116a5:
            {
                var a0 = r.Bool(); Decontamination.SetEnabled(a0);
                return true;
            }
            case 0x09bb798a:
            {
                Decontamination.Begin();
                return true;
            }
            case 0x802cbcaf:
            {
                var answer = Cassie.IsSpeaking; w.Bool(answer);
                return true;
            }
            case 0x6260cea3:
            {
                var a0 = r.Text(); var answer = Cassie.Knows(a0); w.Bool(answer);
                return true;
            }
            case 0xbee005c0:
            {
                var a0 = r.Text(); var answer = Cassie.GetDuration(a0); w.Float(answer);
                return true;
            }
            case 0x3937cf0e:
            {
                var a0 = r.Text(); var a1 = (r.Bool() ? r.Text() : (string?)null); var a2 = r.Bool(); Cassie.Say(a0, a1, a2);
                return true;
            }
            case 0x1a98cdbd:
            {
                Cassie.Clear();
                return true;
            }
            case 0xac29b931:
            {
                var a0 = (WaveKind)r.UInt(); var answer = Respawn.GetTimeLeft(a0); w.Float(answer);
                return true;
            }
            case 0x279e64b4:
            {
                var a0 = (WaveKind)r.UInt(); var a1 = r.Float(); Respawn.SetTimeLeft(a0, a1);
                return true;
            }
            case 0x73bd37fb:
            {
                var a0 = (WaveKind)r.UInt(); var answer = Respawn.GetTokens(a0); w.Int(answer);
                return true;
            }
            case 0xdbd6ac0a:
            {
                var a0 = (WaveKind)r.UInt(); var a1 = r.Int(); Respawn.SetTokens(a0, a1);
                return true;
            }
            case 0x14d6437c:
            {
                var a0 = (Faction)r.UInt(); var answer = Respawn.GetInfluence(a0); w.Float(answer);
                return true;
            }
            case 0x3b7e3089:
            {
                var a0 = (Faction)r.UInt(); var a1 = r.Float(); Respawn.SetInfluence(a0, a1);
                return true;
            }
            case 0x5ea7ce96:
            {
                var a0 = (WaveKind)r.UInt(); Respawn.Spawn(a0);
                return true;
            }
            case 0xdd98de54:
            {
                var a0 = (WaveKind)r.UInt(); Respawn.Arrive(a0);
                return true;
            }
            case 0x9a926996:
            {
                var answer = Scp914.Knob; w.UInt((uint)answer);
                return true;
            }
            case 0x7916b5a7:
            {
                var a0 = (KnobSetting)r.UInt(); Scp914.Knob = a0;
                return true;
            }
            case 0xf055d67e:
            {
                var answer = Scp914.IsRunning; w.Bool(answer);
                return true;
            }
            case 0x3cf213d3:
            {
                Scp914.Activate();
                return true;
            }
            case 0x8e15d767:
            {
                var answer = Scp914.Position; { if (answer is { } v0) { w.Bool(true); w.Vector3(v0); } else { w.Bool(false); } }
                return true;
            }
            case 0xeaaef827:
            {
                var a0 = new Player(r.UInt()); var answer = Scp079.GetExperience(a0); w.UInt((uint)answer);
                return true;
            }
            case 0x9c652f7a:
            {
                var a0 = new Player(r.UInt()); var a1 = (int)r.UInt(); Scp079.SetExperience(a0, a1);
                return true;
            }
            case 0x8afbd32f:
            {
                var a0 = new Player(r.UInt()); var answer = Scp079.GetLevel(a0); w.UInt((uint)answer);
                return true;
            }
            case 0x5436dcd0:
            {
                var a0 = new Player(r.UInt()); var a1 = (int)r.UInt(); Scp079.SetLevel(a0, a1);
                return true;
            }
            case 0xb44e0caa:
            {
                var a0 = new Player(r.UInt()); var answer = Scp079.GetEnergy(a0); w.Float(answer);
                return true;
            }
            case 0x652665c3:
            {
                var a0 = new Player(r.UInt()); var a1 = r.Float(); Scp079.SetEnergy(a0, a1);
                return true;
            }
            case 0x6b986d2d:
            {
                var a0 = new Player(r.UInt()); var answer = Scp079.GetMaxEnergy(a0); w.Float(answer);
                return true;
            }
            case 0xc11cfc80:
            {
                var a0 = new Player(r.UInt()); var answer = Scp079.GetCamera(a0); { if (answer is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } }
                return true;
            }
            case 0x6dccb3ce:
            {
                var a0 = new Player(r.UInt()); var a1 = new Camera(r.UInt()); Scp079.SetCamera(a0, a1);
                return true;
            }
            case 0x369b2a13:
            {
                var a0 = new Player(r.UInt()); var a1 = r.Float(); Scp079.CutSignal(a0, a1);
                return true;
            }
            case 0x2b3411d4:
            {
                var a0 = new Player(r.UInt()); var answer = Scp079.HasSignal(a0); w.Bool(answer);
                return true;
            }
            case 0xf92e2d3c:
            {
                var answer = Intercom.State; w.UInt((uint)answer);
                return true;
            }
            case 0xbbd162d4:
            {
                var answer = Intercom.Speaker; { if (answer is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } }
                return true;
            }
            case 0x48736759:
            {
                var answer = Intercom.TimeLeft; w.Float(answer);
                return true;
            }
            case 0xcf56ffc7:
            {
                var a0 = (r.Bool() ? r.Text() : (string?)null); Intercom.SetText(a0);
                return true;
            }
            case 0x148c0b76:
            {
                Intercom.Reset();
                return true;
            }
            case 0xd34bb046:
            {
                var a0 = r.List(static (ref Reader r) => Setting.Read(ref r)); Settings.Define(a0);
                return true;
            }
            default: return false;
        }
    }
}
