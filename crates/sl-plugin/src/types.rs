//! The names the game gives to its roles, items, rooms and so on.
use serde::{Deserialize, Serialize};

macro_rules! names {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[repr(u8)]
        pub enum $name { $($(#[$vmeta])* $variant),* }
        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),*];
            /// The value with this index in [`Self::ALL`].
            pub fn from_index(index: usize) -> Option<Self> {
                Self::ALL.get(index).copied()
            }
            pub fn name(self) -> &'static str {
                match self { $(Self::$variant => stringify!($variant)),* }
            }
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.pad(self.name())
            }
        }
        /// Reads a name without looking at upper and lower case.
        impl std::str::FromStr for $name {
            type Err = String;
            fn from_str(text: &str) -> Result<Self, String> {
                Self::ALL.iter().copied().find(|v| v.name().eq_ignore_ascii_case(text))
                    .ok_or_else(|| format!("{text:?} is no {}", stringify!($name)))
            }
        }
    };
}

/// A role a player can have.
#[repr(i8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RoleTypeId {
    #[default]
    None = -1,
    Scp173,
    ClassD,
    Spectator,
    Scp106,
    NtfSpecialist,
    Scp049,
    Scientist,
    Scp079,
    ChaosConscript,
    Scp096,
    Scp0492,
    NtfSergeant,
    NtfCaptain,
    NtfPrivate,
    Tutorial,
    FacilityGuard,
    Scp939,
    CustomRole,
    ChaosRifleman,
    ChaosMarauder,
    ChaosRepressor,
    Overwatch,
    Filmmaker,
    Scp3114,
    Destroyed,
    Flamingo,
    AlphaFlamingo,
    ZombieFlamingo,
    NtfFlamingo,
    ChaosFlamingo,
    Scp953,
    DrivableChaosCar,
}
impl RoleTypeId {
    pub const ALL: [Self; 33] = {
        use RoleTypeId::*;
        [
            None, Scp173, ClassD, Spectator, Scp106, NtfSpecialist, Scp049, Scientist, Scp079,
            ChaosConscript, Scp096, Scp0492, NtfSergeant, NtfCaptain, NtfPrivate, Tutorial,
            FacilityGuard, Scp939, CustomRole, ChaosRifleman, ChaosMarauder, ChaosRepressor,
            Overwatch, Filmmaker, Scp3114, Destroyed, Flamingo, AlphaFlamingo, ZombieFlamingo,
            NtfFlamingo, ChaosFlamingo, Scp953, DrivableChaosCar,
        ]
    };
    /// The role with the number the game uses, from -1 to 31.
    pub fn from_i8(value: i8) -> Option<Self> {
        usize::try_from(i16::from(value) + 1).ok().and_then(|i| Self::ALL.get(i).copied())
    }
    pub fn team(self) -> Team {
        use RoleTypeId::*;
        match self {
            Scp173 | Scp106 | Scp049 | Scp079 | Scp096 | Scp0492 | Scp939 | Scp3114 | Scp953
            | ZombieFlamingo => Team::Scps,
            ClassD => Team::ClassD,
            Scientist => Team::Scientists,
            NtfSpecialist | NtfSergeant | NtfCaptain | NtfPrivate | FacilityGuard | NtfFlamingo => {
                Team::FoundationForces
            }
            ChaosConscript | ChaosRifleman | ChaosMarauder | ChaosRepressor | ChaosFlamingo => {
                Team::ChaosInsurgency
            }
            Tutorial | DrivableChaosCar => Team::OtherAlive,
            Flamingo | AlphaFlamingo => Team::Flamingos,
            None | Spectator | Overwatch | Filmmaker | Destroyed | CustomRole => Team::Dead,
        }
    }
    pub fn faction(self) -> Faction {
        self.team().faction()
    }
    pub fn is_alive(self) -> bool {
        self.team() != Team::Dead
    }
    pub fn is_scp(self) -> bool {
        self.team() == Team::Scps
    }
    /// Alive and neither an SCP nor a flamingo.
    pub fn is_human(self) -> bool {
        use RoleTypeId::*;
        !matches!(self.team(), Team::Dead | Team::Scps)
            && !matches!(self, Flamingo | AlphaFlamingo | ZombieFlamingo | NtfFlamingo | ChaosFlamingo)
    }
}
impl std::fmt::Display for RoleTypeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(&format!("{self:?}"))
    }
}
/// Reads the name of a role, or its number.
impl std::str::FromStr for RoleTypeId {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        if let Some(role) = text.parse().ok().and_then(Self::from_i8) {
            return Ok(role);
        }
        Self::ALL.into_iter().find(|r| format!("{r:?}").eq_ignore_ascii_case(text))
            .ok_or_else(|| format!("{text:?} is no role"))
    }
}

names!(Team {
    Scps, FoundationForces, ChaosInsurgency, Scientists, ClassD, #[default] Dead, OtherAlive,
    Flamingos,
});
impl Team {
    pub fn faction(self) -> Faction {
        match self {
            Team::Scps => Faction::Scp,
            Team::Flamingos => Faction::Flamingos,
            Team::FoundationForces | Team::Scientists => Faction::FoundationStaff,
            Team::ChaosInsurgency | Team::ClassD => Faction::FoundationEnemy,
            Team::Dead | Team::OtherAlive => Faction::Unclassified,
        }
    }
}
names!(
    /// The sides that win a round together.
    Faction { #[default] Unclassified, FoundationStaff, FoundationEnemy, Scp, Flamingos }
);
names!(
    /// Why a player got a role.
    RoleChangeReason {
        #[default] None, RoundStart, LateJoin, Respawn, Died, Escaped, Revived, RemoteAdmin,
        Destroyed, RespawnMiniwave, ItemUsage, Resurrected,
    }
);
names!(LeadingTeam { FacilityForces, ChaosInsurgency, Anomalies, Flamingos, #[default] Draw });
names!(
    /// Where a hit landed.
    Hitbox { #[default] Body, Limb, Headshot }
);
names!(
    /// Why an item entered an inventory.
    AddReason {
        #[default] Undefined, PickedUp, AdminCommand, StartingItem, Scp914Upgrade, StatusEffect,
        Scp2536,
    }
);

macro_rules! item_types {
    ($($name:ident),* $(,)?) => {
        /// An item. `None` is -1 and the rest count up from zero.
        #[repr(i32)]
        #[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub enum ItemType { #[default] None = -1, $($name),* }
        impl ItemType {
            /// Every item but `None`.
            pub const ALL: &'static [ItemType] = &[$(ItemType::$name),*];
        }
    };
}
item_types!(
    KeycardJanitor, KeycardScientist, KeycardResearchCoordinator, KeycardZoneManager,
    KeycardGuard, KeycardMTFPrivate, KeycardContainmentEngineer, KeycardMTFOperative,
    KeycardMTFCaptain, KeycardFacilityManager, KeycardChaosInsurgency, KeycardO5, Radio,
    GunCOM15, Medkit, Flashlight, MicroHID, SCP500, SCP207, Ammo12gauge, GunE11SR, GunCrossvec,
    Ammo556x45, GunFSP9, GunLogicer, GrenadeHE, GrenadeFlash, Ammo44cal, Ammo762x39, Ammo9x19,
    GunCOM18, SCP018, SCP268, Adrenaline, Painkillers, Coin, ArmorLight, ArmorCombat,
    ArmorHeavy, GunRevolver, GunAK, GunShotgun, SCP330, SCP2176, SCP244a, SCP244b, SCP1853,
    ParticleDisruptor, GunCom45, SCP1576, Jailbird, AntiSCP207, GunFRMG0, GunA7, Lantern,
    SCP1344, Snowball, Coal, SpecialCoal, SCP1507Tape, DebugRagdollMover, SurfaceAccessPass,
    GunSCP127, KeycardCustomTaskForce, KeycardCustomSite02, KeycardCustomManagement,
    KeycardCustomMetalCase, MarshmallowItem, SCP1509, Scp021J,
);
impl ItemType {
    pub fn all() -> impl Iterator<Item = Self> {
        Self::ALL.iter().copied()
    }
    /// The item with the number the game uses.
    pub fn from_i32(value: i32) -> Option<Self> {
        usize::try_from(value).ok().and_then(|i| Self::ALL.get(i).copied())
    }
    pub fn is_ammo(self) -> bool {
        use ItemType::*;
        matches!(self, Ammo12gauge | Ammo556x45 | Ammo44cal | Ammo762x39 | Ammo9x19)
    }
    pub fn is_armor(self) -> bool {
        matches!(self, Self::ArmorLight | Self::ArmorCombat | Self::ArmorHeavy)
    }
    pub fn is_keycard(self) -> bool {
        format!("{self:?}").starts_with("Keycard") || self == Self::SurfaceAccessPass
    }
    pub fn is_firearm(self) -> bool {
        format!("{self:?}").starts_with("Gun") || self == Self::ParticleDisruptor
    }
}
impl std::fmt::Display for ItemType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(&format!("{self:?}"))
    }
}
/// Reads the name of an item, or its number.
impl std::str::FromStr for ItemType {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        if let Some(item) = text.parse().ok().and_then(Self::from_i32) {
            return Ok(item);
        }
        Self::all().find(|i| format!("{i:?}").eq_ignore_ascii_case(text))
            .ok_or_else(|| format!("{text:?} is no item"))
    }
}

names!(
    /// The status effects of players. The ones from `MarshmallowEffect` on only work during
    /// the holidays they belong to.
    Effect {
        #[default] Scp1853, AmnesiaVision, AmnesiaItems, Asphyxiated, Scp1344, Scp1344Detected,
        Bleeding, Blurred, Burned, Concussed, Corroding, PocketCorroding, Deafened,
        Decontaminating, Disabled, Ensnared, Exhausted, Flashed, Hemorrhage, Hypothermia,
        Invigorated, Poisoned, Scp207, Invisible, Sinkhole, Stained, SeveredHands, RainbowTaste,
        BodyshotReduction, DamageReduction, MovementBoost, Vitality, Traumatized, CardiacArrest,
        SoundtrackMute, SpawnProtected, InsufficientLighting, Scanned, Strangled, Ghostly,
        SilentWalk, FogControl, Slowness, Blindness, SeveredEyes, PitDeath, Scp1576, Fade,
        Lightweight, HeavyFooted, Scp1509Resurrected, NightVision, FocusedVision,
        AnomalousRegeneration, AnomalousTarget, MouseLock, Hexed, Grappled, BarbedWire,
        AntiScp207, Rappelling, MarshmallowEffect, BecomingFlamingo, Scp559Effect, Scp956Target,
        Snowed, SugarRush, Spicy, Prismatic, Metal, SugarHigh, SugarCrave, OrangeCandy,
        OrangeWitness, TraumatizedByEvil, WhiteCandy, SlowMetabolism, TemporaryBypass,
    }
);
names!(RoomName {
    #[default] Unnamed, LczClassDSpawn, LczComputerRoom, LczCheckpointA, LczCheckpointB,
    LczToilets, LczArmory, Lcz173, LczGlassroom, Lcz330, Lcz914, LczGreenhouse, LczAirlock,
    HczCheckpointToEntranceZone, HczCheckpointA, HczCheckpointB, HczWarhead, Hcz049, Hcz079,
    Hcz096, Hcz106, Hcz939, HczMicroHID, HczArmory, HczServers, HczTesla, EzCollapsedTunnel,
    EzGateA, EzGateB, EzRedroom, EzEvacShelter, EzIntercom, EzOfficeStoried, EzOfficeLarge,
    EzOfficeSmall, SzExterior, Pocket, HczTestroom, Hcz127, HczAcroamaticAbatement,
    HczWaysideIncinerator, HczRampTunnel, LczCheckpointC, HczCheckpointC, LczGreenhouse2,
    Hcz953, SzGateA, SzGateB, SzCassie, SzGarage,
});
names!(RoomShape { #[default] Undefined, Endroom, Straight, Curve, TShape, XShape });
names!(FacilityZone { #[default] None, LightContainment, HeavyContainment, Entrance, Surface, Other });
names!(ElevatorGroup {
    #[default] GateA01, GateB, LczA01, LczA02, LczB01, LczB02, Nuke01, Scp049, Nuke02, ServerRoom,
    GateA02, Scp914, LczC01, LczC02, SzMiniwaveSpawn01, SzMiniwaveSpawn02, SzMiniwaveSpawn03,
    SzMiniwaveSpawn04, SzMiniwaveSpawn05, Scp953,
});
names!(ElevatorSequence { StartingSequence, DoorClosing, MovingAway, Arriving, DoorOpening, #[default] Ready });
names!(DoorKind {
    /// An ordinary door, which explosions can destroy.
    #[default] Breakable,
    Checkpoint,
    /// A gate, which SCP-096 can pry open.
    Gate,
    NonInteractable,
    Dummy,
});
names!(LockerKind {
    /// The tall lockers with two doors.
    #[default] Standard,
    /// The big ones with ten chambers for weapons and ammunition.
    WeaponGrid,
    /// The narrow ones in armouries, with one door in front of everything.
    RifleRack,
    /// The small ones on walls, with medical items.
    WallCabinet,
    /// The glass cases of SCP items.
    Pedestal,
    MicroHid,
    ExperimentalWeapon,
    Scp127,
    Personnel,
});
names!(
    /// The settings of SCP-914.
    KnobSetting { Rough, Coarse, #[default] OneToOne, Fine, VeryFine }
);
names!(IntercomState { #[default] Ready, Starting, InUse, Cooldown, NotFound });
names!(
    /// The candies of SCP-330.
    Candy {
        #[default] None, Rainbow, Yellow, Purple, Red, Green, Blue, Pink, Orange, White, Gray,
        Black, Brown, Evil,
    }
);
names!(Scp096State { #[default] Docile, Distressed, Enraged, Calming });
names!(LungeState { #[default] None, Triggered, LandHit, LandRegular, LandHarsh });
names!(
    /// What a player leaves as.
    EscapeScenario { #[default] None, ClassD, CuffedClassD, Scientist, CuffedScientist, Custom }
);
names!(MovementState { Crouching, Sneaking, #[default] Walking, Sprinting });
names!(PingType { Generator, Projectile, MicroHid, Human, Elevator, Door, #[default] Default });
names!(Emotion { #[default] Neutral, Happy, AwkwardSmile, Scared, Angry, Chad, Ogre });
names!(DecontaminationState { #[default] Countdown, Disabled, Decontaminating });
names!(BanKind { #[default] UserId, Ip });
names!(PrimitiveShape { Sphere, Capsule, Cylinder, #[default] Cube, Plane, Quad });
names!(ColliderShape { #[default] Box, Sphere, Capsule });
names!(LightKind { Spot, Directional, #[default] Point });
names!(LightShadows { None, #[default] Hard, Soft });
names!(
    /// The camera models of the camera toy.
    CameraModel { #[default] Lcz, Hcz, Ez, EzArm, Sz }
);
names!(TargetModel { #[default] Sport, Dboy, Binary });
names!(
    /// The waves that bring players back.
    WaveKind { #[default] Ntf, Chaos, NtfMini, ChaosMini }
);
names!(
    /// The permissions of the Remote Admin panel, in the order of the game.
    Permission {
        #[default] KickingAndShortTermBanning, BanningUpToDay, LongTermBanning, ForceclassSelf,
        ForceclassToSpectator, ForceclassWithoutRestrictions, GivingItems, WarheadEvents,
        RespawnEvents, RoundEvents, SetGroup, GameplayData, Overwatch, FacilityManagement,
        PlayersManagement, PermissionsManagement, ServerConsoleCommands, ViewHiddenBadges,
        ServerConfigs, Broadcasting, PlayerSensitiveDataAccess, Noclip, AFKImmunity, AdminChat,
        ViewHiddenGlobalBadges, Announcer, Effects, FriendlyFireDetectorImmunity,
        FriendlyFireDetectorTempDisable, ServerLogLiveFeed, ExecuteAs, Vanish,
    }
);
names!(Achievement {
    #[default] TurnThemAll, Pacified, MelancholyOfDecay, DontBlink, LightsOut, ItsAlwaysLeft,
    AccessGranted, DeltaCommand, ProceedWithCaution, Friendship, ForScience, IsThisThingOn,
    FireInTheHole, HeWillBeBack, BePoliteBeEfficient, ExecutiveAccess, SecureContainProtect,
    TMinus, ChangeInCommand, ThatCanBeUseful, JustResources, ThatWasClose, SomethingDoneRight,
    WalkItOff, AnomalouslyEfficient, MicrowaveMeal, EscapeArtist, Escape207, CrisisAverted,
    DidntEvenFeelThat, IllPassThanks, Overcurrent, PropertyOfChaos, Overtime, RuleBreaker,
    CompleteTheMission, ArmyOfOne, Lmgg, OnSpeakingTerms, HatsOffToYou, Hawkeye, AmnesticAmbush,
    AfterlifeCommunicator, TheEnemyOfMyEnemy, SignalLost, ThinkFast, TrilateralTermination,
    MutuallyAssuredDestruction, UndeadSpaceProgram, ArizonaRanger, Matador, ToothAndNail,
    Underdog, ObjectClassThaumiel,
});
names!(
    /// What hurt a player.
    DamageKind {
        Recontainment, Firearm, Warhead,
        /// Falls, SCP-207, decontamination and the other causes with a text of the game, in
        /// [`Damage::reason`](crate::events::Damage::reason).
        Universal,
        Scp, Scp096, Scp049, MicroHid,
        /// A text chosen by a plugin or a command.
        #[default] Custom,
        Explosion, Scp018, Disruptor, Jailbird, Scp939, Scp3114, Scp1507, Scp956, Snowball,
        CustomFirearm,
        /// Leaves no body and drops nothing.
        Silent,
        Scp1509, GrayCandy, Marshmallow, Scp953, Tesla,
    }
);

macro_rules! flags {
    ($(#[$meta:meta])* $name:ident: $ty:ident { $($(#[$fmeta:meta])* $flag:ident = $value:expr),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub struct $name(pub $ty);
        impl $name {
            pub const NONE: Self = Self(0);
            $($(#[$fmeta])* pub const $flag: Self = Self($value);)*
            /// Whether every flag of `other` is set.
            pub fn has(self, other: Self) -> bool {
                self.0 & other.0 == other.0
            }
        }
        impl std::ops::BitOr for $name {
            type Output = Self;
            fn bitor(self, other: Self) -> Self {
                Self(self.0 | other.0)
            }
        }
        impl std::ops::BitOrAssign for $name {
            fn bitor_assign(&mut self, other: Self) {
                self.0 |= other.0;
            }
        }
    };
}
flags!(
    /// What a door, locker or generator asks for.
    DoorPermissions: u16 {
        CHECKPOINTS = 1, EXIT_GATES = 2, INTERCOM = 4, ALPHA_WARHEAD = 8, CONTAINMENT_1 = 0x10,
        CONTAINMENT_2 = 0x20, CONTAINMENT_3 = 0x40, ARMORY_1 = 0x80, ARMORY_2 = 0x100,
        ARMORY_3 = 0x200, SCP_OVERRIDE = 0x400, ALL = 0x7ff,
    }
);
flags!(
    /// Why a door is locked. Each reason is set and lifted on its own.
    DoorLock: u16 {
        SCP_079 = 1, SCP_079_LOCKDOWN = 2, WARHEAD = 4,
        /// The lock of commands and plugins.
        ADMIN = 8,
        DECONTAMINATION = 0x10, DECONTAMINATION_EVACUATION = 0x20, SPECIAL = 0x40,
        NO_POWER = 0x80, ISOLATION = 0x100, SCP_2176 = 0x200,
    }
);
flags!(
    /// Whether a role change hands out the items of the role and moves the player.
    SpawnFlags: u8 {
        INVENTORY = 1, SPAWN_POINT = 2, INTRO = 4, ALL = 7,
    }
);
flags!(
    /// The lines shown under the name of a player others look at.
    InfoArea: u32 {
        NICKNAME = 1, BADGE = 2, CUSTOM_INFO = 4, ROLE = 8, UNIT = 0x10, POWER_STATUS = 0x20,
        ALL = 0x3f,
    }
);
flags!(
    /// Whether a primitive can be seen and touched.
    PrimitiveFlags: u8 { COLLIDABLE = 1, VISIBLE = 2, ALL = 3 }
);

#[test]
fn numbers_and_names_match() {
    assert_eq!(RoleTypeId::from_i8(-1), Some(RoleTypeId::None));
    assert_eq!(RoleTypeId::from_i8(31), Some(RoleTypeId::DrivableChaosCar));
    assert_eq!(RoleTypeId::from_i8(32), None);
    for (i, role) in RoleTypeId::ALL.into_iter().enumerate() {
        assert_eq!(role as i32, i as i32 - 1);
        assert_eq!(role.to_string().to_uppercase().parse(), Ok(role));
    }
    assert_eq!("7".parse(), Ok(RoleTypeId::Scp079));
    assert_eq!("gune11sr".parse(), Ok(ItemType::GunE11SR));
    assert!(ItemType::GunSCP127.is_firearm() && ItemType::KeycardO5.is_keycard());
    assert_eq!(Effect::ALL.len(), 78);
    assert_eq!(Permission::Vanish as u8, 31);
    assert_eq!("scp207".parse(), Ok(Effect::Scp207));
}
