// Written by `cargo run -p sl-csharp`. Do not change it by hand.
#nullable enable
using System;
using System.Collections.Generic;
using System.Numerics;

namespace Patina;

/// <summary>A role a player can have.</summary>
public enum RoleTypeId
{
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

public enum Team
{
    Scps,
    FoundationForces,
    ChaosInsurgency,
    Scientists,
    ClassD,
    Dead,
    OtherAlive,
    Flamingos,
}

/// <summary>The sides that win a round together.</summary>
public enum Faction
{
    Unclassified,
    FoundationStaff,
    FoundationEnemy,
    Scp,
    Flamingos,
}

/// <summary>Why a player got a role.</summary>
public enum RoleChangeReason
{
    None,
    RoundStart,
    LateJoin,
    Respawn,
    Died,
    Escaped,
    Revived,
    RemoteAdmin,
    Destroyed,
    RespawnMiniwave,
    ItemUsage,
    Resurrected,
}

public enum LeadingTeam
{
    FacilityForces,
    ChaosInsurgency,
    Anomalies,
    Flamingos,
    Draw,
}

/// <summary>Where a hit landed.</summary>
public enum Hitbox
{
    Body,
    Limb,
    Headshot,
}

/// <summary>Why an item entered an inventory.</summary>
public enum AddReason
{
    Undefined,
    PickedUp,
    AdminCommand,
    StartingItem,
    Scp914Upgrade,
    StatusEffect,
    Scp2536,
}

/// <summary>An item.</summary>
public enum ItemType
{
    None = -1,
    KeycardJanitor,
    KeycardScientist,
    KeycardResearchCoordinator,
    KeycardZoneManager,
    KeycardGuard,
    KeycardMTFPrivate,
    KeycardContainmentEngineer,
    KeycardMTFOperative,
    KeycardMTFCaptain,
    KeycardFacilityManager,
    KeycardChaosInsurgency,
    KeycardO5,
    Radio,
    GunCOM15,
    Medkit,
    Flashlight,
    MicroHID,
    SCP500,
    SCP207,
    Ammo12gauge,
    GunE11SR,
    GunCrossvec,
    Ammo556x45,
    GunFSP9,
    GunLogicer,
    GrenadeHE,
    GrenadeFlash,
    Ammo44cal,
    Ammo762x39,
    Ammo9x19,
    GunCOM18,
    SCP018,
    SCP268,
    Adrenaline,
    Painkillers,
    Coin,
    ArmorLight,
    ArmorCombat,
    ArmorHeavy,
    GunRevolver,
    GunAK,
    GunShotgun,
    SCP330,
    SCP2176,
    SCP244a,
    SCP244b,
    SCP1853,
    ParticleDisruptor,
    GunCom45,
    SCP1576,
    Jailbird,
    AntiSCP207,
    GunFRMG0,
    GunA7,
    Lantern,
    SCP1344,
    Snowball,
    Coal,
    SpecialCoal,
    SCP1507Tape,
    DebugRagdollMover,
    SurfaceAccessPass,
    GunSCP127,
    KeycardCustomTaskForce,
    KeycardCustomSite02,
    KeycardCustomManagement,
    KeycardCustomMetalCase,
    MarshmallowItem,
    SCP1509,
    Scp021J,
}

/// <summary>The status effects of players. The ones from <c>MarshmallowEffect</c> on only work during the holidays they belong to.</summary>
public enum Effect
{
    Scp1853,
    AmnesiaVision,
    AmnesiaItems,
    Asphyxiated,
    Scp1344,
    Scp1344Detected,
    Bleeding,
    Blurred,
    Burned,
    Concussed,
    Corroding,
    PocketCorroding,
    Deafened,
    Decontaminating,
    Disabled,
    Ensnared,
    Exhausted,
    Flashed,
    Hemorrhage,
    Hypothermia,
    Invigorated,
    Poisoned,
    Scp207,
    Invisible,
    Sinkhole,
    Stained,
    SeveredHands,
    RainbowTaste,
    BodyshotReduction,
    DamageReduction,
    MovementBoost,
    Vitality,
    Traumatized,
    CardiacArrest,
    SoundtrackMute,
    SpawnProtected,
    InsufficientLighting,
    Scanned,
    Strangled,
    Ghostly,
    SilentWalk,
    FogControl,
    Slowness,
    Blindness,
    SeveredEyes,
    PitDeath,
    Scp1576,
    Fade,
    Lightweight,
    HeavyFooted,
    Scp1509Resurrected,
    NightVision,
    FocusedVision,
    AnomalousRegeneration,
    AnomalousTarget,
    MouseLock,
    Hexed,
    Grappled,
    BarbedWire,
    AntiScp207,
    Rappelling,
    MarshmallowEffect,
    BecomingFlamingo,
    Scp559Effect,
    Scp956Target,
    Snowed,
    SugarRush,
    Spicy,
    Prismatic,
    Metal,
    SugarHigh,
    SugarCrave,
    OrangeCandy,
    OrangeWitness,
    TraumatizedByEvil,
    WhiteCandy,
    SlowMetabolism,
    TemporaryBypass,
}

public enum RoomName
{
    Unnamed,
    LczClassDSpawn,
    LczComputerRoom,
    LczCheckpointA,
    LczCheckpointB,
    LczToilets,
    LczArmory,
    Lcz173,
    LczGlassroom,
    Lcz330,
    Lcz914,
    LczGreenhouse,
    LczAirlock,
    HczCheckpointToEntranceZone,
    HczCheckpointA,
    HczCheckpointB,
    HczWarhead,
    Hcz049,
    Hcz079,
    Hcz096,
    Hcz106,
    Hcz939,
    HczMicroHID,
    HczArmory,
    HczServers,
    HczTesla,
    EzCollapsedTunnel,
    EzGateA,
    EzGateB,
    EzRedroom,
    EzEvacShelter,
    EzIntercom,
    EzOfficeStoried,
    EzOfficeLarge,
    EzOfficeSmall,
    SzExterior,
    Pocket,
    HczTestroom,
    Hcz127,
    HczAcroamaticAbatement,
    HczWaysideIncinerator,
    HczRampTunnel,
    LczCheckpointC,
    HczCheckpointC,
    LczGreenhouse2,
    Hcz953,
    SzGateA,
    SzGateB,
    SzCassie,
    SzGarage,
}

public enum RoomShape
{
    Undefined,
    Endroom,
    Straight,
    Curve,
    TShape,
    XShape,
}

public enum FacilityZone
{
    None,
    LightContainment,
    HeavyContainment,
    Entrance,
    Surface,
    Other,
}

public enum ElevatorGroup
{
    GateA01,
    GateB,
    LczA01,
    LczA02,
    LczB01,
    LczB02,
    Nuke01,
    Scp049,
    Nuke02,
    ServerRoom,
    GateA02,
    Scp914,
    LczC01,
    LczC02,
    SzMiniwaveSpawn01,
    SzMiniwaveSpawn02,
    SzMiniwaveSpawn03,
    SzMiniwaveSpawn04,
    SzMiniwaveSpawn05,
    Scp953,
}

public enum ElevatorSequence
{
    StartingSequence,
    DoorClosing,
    MovingAway,
    Arriving,
    DoorOpening,
    Ready,
}

public enum DoorKind
{
    /// <summary>An ordinary door, which explosions can destroy.</summary>
    Breakable,
    Checkpoint,
    /// <summary>A gate, which SCP-096 can pry open.</summary>
    Gate,
    NonInteractable,
    Dummy,
}

public enum LockerKind
{
    /// <summary>The tall lockers with two doors.</summary>
    Standard,
    /// <summary>The big ones with ten chambers for weapons and ammunition.</summary>
    WeaponGrid,
    /// <summary>The narrow ones in armouries, with one door in front of everything.</summary>
    RifleRack,
    /// <summary>The small ones on walls, with medical items.</summary>
    WallCabinet,
    /// <summary>The glass cases of SCP items.</summary>
    Pedestal,
    MicroHid,
    ExperimentalWeapon,
    Scp127,
    Personnel,
}

/// <summary>The settings of SCP-914.</summary>
public enum KnobSetting
{
    Rough,
    Coarse,
    OneToOne,
    Fine,
    VeryFine,
}

public enum IntercomState
{
    Ready,
    Starting,
    InUse,
    Cooldown,
    NotFound,
}

/// <summary>The candies of SCP-330.</summary>
public enum Candy
{
    None,
    Rainbow,
    Yellow,
    Purple,
    Red,
    Green,
    Blue,
    Pink,
    Orange,
    White,
    Gray,
    Black,
    Brown,
    Evil,
}

public enum Scp096State
{
    Docile,
    Distressed,
    Enraged,
    Calming,
}

public enum LungeState
{
    None,
    Triggered,
    LandHit,
    LandRegular,
    LandHarsh,
}

/// <summary>What a player leaves as.</summary>
public enum EscapeScenario
{
    None,
    ClassD,
    CuffedClassD,
    Scientist,
    CuffedScientist,
    Custom,
}

public enum MovementState
{
    Crouching,
    Sneaking,
    Walking,
    Sprinting,
}

public enum PingType
{
    Generator,
    Projectile,
    MicroHid,
    Human,
    Elevator,
    Door,
    Default,
}

public enum Emotion
{
    Neutral,
    Happy,
    AwkwardSmile,
    Scared,
    Angry,
    Chad,
    Ogre,
}

public enum DecontaminationState
{
    Countdown,
    Disabled,
    Decontaminating,
}

public enum BanKind
{
    UserId,
    Ip,
}

public enum PrimitiveShape
{
    Sphere,
    Capsule,
    Cylinder,
    Cube,
    Plane,
    Quad,
}

public enum ColliderShape
{
    Box,
    Sphere,
    Capsule,
}

public enum LightKind
{
    Spot,
    Directional,
    Point,
}

public enum LightShadows
{
    None,
    Hard,
    Soft,
}

/// <summary>The camera models of the camera toy.</summary>
public enum CameraModel
{
    Lcz,
    Hcz,
    Ez,
    EzArm,
    Sz,
}

public enum TargetModel
{
    Sport,
    Dboy,
    Binary,
}

/// <summary>The waves that bring players back.</summary>
public enum WaveKind
{
    Ntf,
    Chaos,
    NtfMini,
    ChaosMini,
}

/// <summary>The permissions of the Remote Admin panel, in the order of the game.</summary>
public enum Permission
{
    KickingAndShortTermBanning,
    BanningUpToDay,
    LongTermBanning,
    ForceclassSelf,
    ForceclassToSpectator,
    ForceclassWithoutRestrictions,
    GivingItems,
    WarheadEvents,
    RespawnEvents,
    RoundEvents,
    SetGroup,
    GameplayData,
    Overwatch,
    FacilityManagement,
    PlayersManagement,
    PermissionsManagement,
    ServerConsoleCommands,
    ViewHiddenBadges,
    ServerConfigs,
    Broadcasting,
    PlayerSensitiveDataAccess,
    Noclip,
    AFKImmunity,
    AdminChat,
    ViewHiddenGlobalBadges,
    Announcer,
    Effects,
    FriendlyFireDetectorImmunity,
    FriendlyFireDetectorTempDisable,
    ServerLogLiveFeed,
    ExecuteAs,
    Vanish,
}

public enum Achievement
{
    TurnThemAll,
    Pacified,
    MelancholyOfDecay,
    DontBlink,
    LightsOut,
    ItsAlwaysLeft,
    AccessGranted,
    DeltaCommand,
    ProceedWithCaution,
    Friendship,
    ForScience,
    IsThisThingOn,
    FireInTheHole,
    HeWillBeBack,
    BePoliteBeEfficient,
    ExecutiveAccess,
    SecureContainProtect,
    TMinus,
    ChangeInCommand,
    ThatCanBeUseful,
    JustResources,
    ThatWasClose,
    SomethingDoneRight,
    WalkItOff,
    AnomalouslyEfficient,
    MicrowaveMeal,
    EscapeArtist,
    Escape207,
    CrisisAverted,
    DidntEvenFeelThat,
    IllPassThanks,
    Overcurrent,
    PropertyOfChaos,
    Overtime,
    RuleBreaker,
    CompleteTheMission,
    ArmyOfOne,
    Lmgg,
    OnSpeakingTerms,
    HatsOffToYou,
    Hawkeye,
    AmnesticAmbush,
    AfterlifeCommunicator,
    TheEnemyOfMyEnemy,
    SignalLost,
    ThinkFast,
    TrilateralTermination,
    MutuallyAssuredDestruction,
    UndeadSpaceProgram,
    ArizonaRanger,
    Matador,
    ToothAndNail,
    Underdog,
    ObjectClassThaumiel,
}

/// <summary>What hurt a player.</summary>
public enum DamageKind
{
    Recontainment,
    Firearm,
    Warhead,
    /// <summary>Falls, SCP-207, decontamination and the other causes with a text of the game, in <c>Damage.Reason</c>.</summary>
    Universal,
    Scp,
    Scp096,
    Scp049,
    MicroHid,
    /// <summary>A text chosen by a plugin or a command.</summary>
    Custom,
    Explosion,
    Scp018,
    Disruptor,
    Jailbird,
    Scp939,
    Scp3114,
    Scp1507,
    Scp956,
    Snowball,
    CustomFirearm,
    /// <summary>Leaves no body and drops nothing.</summary>
    Silent,
    Scp1509,
    GrayCandy,
    Marshmallow,
    Scp953,
    Tesla,
}

/// <summary>Where a command was typed.</summary>
public enum CommandOrigin
{
    RemoteAdmin,
    /// <summary>The console of the server, or a query connection.</summary>
    ServerConsole,
    /// <summary>The console of a player, with a dot before the command.</summary>
    ClientConsole,
}

public abstract partial record SettingKind
{
    private SettingKind() { }
    internal abstract void Write(Writer w);
    internal static SettingKind Read(ref Reader r) => r.UInt() switch
    {
        1 => new Keybind(r.Int()),
        2 => new Dropdown(r.List(static (ref Reader r) => r.Text())),
        3 => new Buttons(r.Text(), r.Text()),
        4 => new Slider(r.Float(), r.Float(), r.Float(), r.Bool()),
        5 => new Input((int)r.UInt()),
        6 => new Button(r.Text(), r.Float()),
        7 => new Text(),
        _ => new Header(),
    };
    public sealed record Header : SettingKind
    {
        internal override void Write(Writer w) { w.UInt(0); }
    }
    /// <summary>The suggested key, as a Unity <c>KeyCode</c>.</summary>
    public sealed record Keybind(int Key) : SettingKind
    {
        internal override void Write(Writer w) { w.UInt(1); w.Int(Key); }
    }
    public sealed record Dropdown(List<string> Options) : SettingKind
    {
        internal override void Write(Writer w) { w.UInt(2); w.UInt((uint)Options.Count); foreach (var v0 in Options) { w.Text(v0); } }
    }
    public sealed record Buttons(string A, string B) : SettingKind
    {
        internal override void Write(Writer w) { w.UInt(3); w.Text(A); w.Text(B); }
    }
    public sealed record Slider(float Default, float Min, float Max, bool Integer) : SettingKind
    {
        internal override void Write(Writer w) { w.UInt(4); w.Float(Default); w.Float(Min); w.Float(Max); w.Bool(Integer); }
    }
    public sealed record Input(int Limit) : SettingKind
    {
        internal override void Write(Writer w) { w.UInt(5); w.UInt((uint)Math.Clamp(Limit, 0, 0xffff)); }
    }
    /// <summary>A button to press, held for <c>Hold</c> seconds.</summary>
    public sealed record Button(string Label, float Hold) : SettingKind
    {
        internal override void Write(Writer w) { w.UInt(6); w.Text(Label); w.Float(Hold); }
    }
    public sealed record Text : SettingKind
    {
        internal override void Write(Writer w) { w.UInt(7); }
    }
}

/// <summary>What a player chose.</summary>
public abstract partial record SettingAnswer
{
    private SettingAnswer() { }
    internal abstract void Write(Writer w);
    internal static SettingAnswer Read(ref Reader r) => r.UInt() switch
    {
        1 => new Dropdown((int)r.UInt()),
        2 => new Buttons(r.Bool()),
        3 => new Slider(r.Float(), r.Bool()),
        4 => new Input(r.Text()),
        5 => new Pressed(),
        _ => new Keybind(r.Bool()),
    };
    /// <summary>Whether the key is down.</summary>
    public sealed record Keybind(bool Value) : SettingAnswer
    {
        internal override void Write(Writer w) { w.UInt(0); w.Bool(Value); }
    }
    /// <summary>The index of the option.</summary>
    public sealed record Dropdown(int Value) : SettingAnswer
    {
        internal override void Write(Writer w) { w.UInt(1); w.UInt((uint)Value); }
    }
    /// <summary>Whether the second button is chosen.</summary>
    public sealed record Buttons(bool Value) : SettingAnswer
    {
        internal override void Write(Writer w) { w.UInt(2); w.Bool(Value); }
    }
    /// <summary>The value, and whether the player still drags the slider.</summary>
    public sealed record Slider(float Value, bool Dragging) : SettingAnswer
    {
        internal override void Write(Writer w) { w.UInt(3); w.Float(Value); w.Bool(Dragging); }
    }
    public sealed record Input(string Value) : SettingAnswer
    {
        internal override void Write(Writer w) { w.UInt(4); w.Text(Value); }
    }
    public sealed record Pressed : SettingAnswer
    {
        internal override void Write(Writer w) { w.UInt(5); }
    }
}

/// <summary>What a hazard is.</summary>
public enum HazardKind
{
    Tantrum,
    /// <summary>The cloud of SCP-939.</summary>
    AmnesticCloud,
    Sinkhole,
}

/// <summary>The kinds of toys and what can be chosen about them.</summary>
public abstract partial record ToyKind
{
    private ToyKind() { }
    internal abstract void Write(Writer w);
    internal static ToyKind Read(ref Reader r) => r.UInt() switch
    {
        1 => new Light(Patina.Light.Read(ref r)),
        2 => new Text(r.Text(), r.Vector2()),
        3 => new Interactable((Patina.ColliderShape)r.UInt(), r.Float(), r.Bool()),
        4 => new Speaker((int)r.Byte(), r.Bool(), r.Float(), r.Float(), r.Float()),
        5 => new Capybara(r.Bool()),
        6 => new Target((Patina.TargetModel)r.UInt(), r.Bool()),
        7 => new Camera((Patina.CameraModel)r.UInt(), r.Text()),
        _ => new Primitive((Patina.PrimitiveShape)r.UInt(), r.Color(), (Patina.PrimitiveFlags)r.Byte()),
    };
    public sealed record Primitive(Patina.PrimitiveShape Shape, Patina.Color Color, Patina.PrimitiveFlags Flags) : ToyKind
    {
        internal override void Write(Writer w) { w.UInt(0); w.UInt((uint)Shape); w.Color(Color); w.Byte((byte)Flags); }
    }
    public sealed record Light(Patina.Light Value) : ToyKind
    {
        internal override void Write(Writer w) { w.UInt(1); Value.Write(w); }
    }
    /// <summary>A text in the world. <c>{0}</c> and so on are left as they are.</summary>
    public sealed record Text(string Value, Vector2 Size) : ToyKind
    {
        internal override void Write(Writer w) { w.UInt(2); w.Text(Value); w.Vector2(Size); }
    }
    /// <summary>An invisible object players can use with E, for <c>Seconds</c> if it is not 0. See <c>PlayerInteractedToy</c>.</summary>
    public sealed record Interactable(Patina.ColliderShape Shape, float Seconds, bool Locked) : ToyKind
    {
        internal override void Write(Writer w) { w.UInt(3); w.UInt((uint)Shape); w.Float(Seconds); w.Bool(Locked); }
    }
    /// <summary>Plays the audio of <c>Server.SendAudio</c> with the same controller.</summary>
    public sealed record Speaker(int Controller, bool Spatial, float Volume, float MinDistance, float MaxDistance) : ToyKind
    {
        internal override void Write(Writer w) { w.UInt(4); w.Byte((byte)Math.Clamp(Controller, 0, 0xff)); w.Bool(Spatial); w.Float(Volume); w.Float(MinDistance); w.Float(MaxDistance); }
    }
    public sealed record Capybara(bool Collisions) : ToyKind
    {
        internal override void Write(Writer w) { w.UInt(5); w.Bool(Collisions); }
    }
    /// <summary>A shooting target. Everybody sees the results of a <c>Shared</c> one.</summary>
    public sealed record Target(Patina.TargetModel Model, bool Shared) : ToyKind
    {
        internal override void Write(Writer w) { w.UInt(6); w.UInt((uint)Model); w.Bool(Shared); }
    }
    /// <summary>A camera for SCP-079.</summary>
    public sealed record Camera(Patina.CameraModel Model, string Label) : ToyKind
    {
        internal override void Write(Writer w) { w.UInt(7); w.UInt((uint)Model); w.Text(Label); }
    }
}

/// <summary>What <c>Map.GetTarget</c> found.</summary>
public abstract partial record Target
{
    private Target() { }
    internal abstract void Write(Writer w);
    internal static Target Read(ref Reader r) => r.UInt() switch
    {
        1 => new Player(new Patina.Player(r.UInt())),
        2 => new Pickup(new Patina.Pickup(r.UInt())),
        3 => new Window(new Patina.Window(r.UInt())),
        4 => new Door(new Patina.Door(r.UInt())),
        5 => new DoorButton(new Patina.Door(r.UInt())),
        6 => new ElevatorPanel(new Patina.Elevator(r.UInt())),
        7 => new Locker(new Patina.Locker(r.UInt()), (int)r.UInt(), r.Bool()),
        8 => new WarheadStart(),
        9 => new WarheadStop(),
        _ => new Scenery(),
    };
    /// <summary>A wall, or something else that has no handle.</summary>
    public sealed record Scenery : Target
    {
        internal override void Write(Writer w) { w.UInt(0); }
    }
    public sealed record Player(Patina.Player Value) : Target
    {
        internal override void Write(Writer w) { w.UInt(1); w.UInt(Value.Id); }
    }
    public sealed record Pickup(Patina.Pickup Value) : Target
    {
        internal override void Write(Writer w) { w.UInt(2); w.UInt(Value.Id); }
    }
    public sealed record Window(Patina.Window Value) : Target
    {
        internal override void Write(Writer w) { w.UInt(3); w.UInt(Value.Id); }
    }
    /// <summary>The door itself or its frame.</summary>
    public sealed record Door(Patina.Door Value) : Target
    {
        internal override void Write(Writer w) { w.UInt(4); w.UInt(Value.Id); }
    }
    /// <summary>A button or card reader of a door.</summary>
    public sealed record DoorButton(Patina.Door Value) : Target
    {
        internal override void Write(Writer w) { w.UInt(5); w.UInt(Value.Id); }
    }
    /// <summary>A panel in front of a lift or inside it.</summary>
    public sealed record ElevatorPanel(Patina.Elevator Value) : Target
    {
        internal override void Write(Writer w) { w.UInt(6); w.UInt(Value.Id); }
    }
    /// <summary>What opens a chamber of a locker: its door or, on pedestals, also the <c>Keypad</c>.</summary>
    public sealed record Locker(Patina.Locker Value, int Chamber, bool Keypad) : Target
    {
        internal override void Write(Writer w) { w.UInt(7); w.UInt(Value.Id); w.UInt((uint)Chamber); w.Bool(Keypad); }
    }
    /// <summary>The button on the surface.</summary>
    public sealed record WarheadStart : Target
    {
        internal override void Write(Writer w) { w.UInt(8); }
    }
    /// <summary>The button in the warhead room.</summary>
    public sealed record WarheadStop : Target
    {
        internal override void Write(Writer w) { w.UInt(9); }
    }
}

/// <summary>An explosion of <c>Map.Explode</c>.</summary>
public enum ExplosionKind
{
    Grenade,
    Scp018,
    PinkCandy,
    Cola,
    Disruptor,
    Jailbird,
    Custom,
}

/// <summary>What a door, locker or generator asks for.</summary>
[Flags]
public enum DoorPermissions : ushort
{
    None = 0,
    Checkpoints = 1,
    ExitGates = 2,
    Intercom = 4,
    AlphaWarhead = 8,
    Containment1 = 0x10,
    Containment2 = 0x20,
    Containment3 = 0x40,
    Armory1 = 0x80,
    Armory2 = 0x100,
    Armory3 = 0x200,
    ScpOverride = 0x400,
    All = 0x7ff,
}

/// <summary>Why a door is locked. Each reason is set and lifted on its own.</summary>
[Flags]
public enum DoorLock : ushort
{
    None = 0,
    Scp079 = 1,
    Scp079Lockdown = 2,
    Warhead = 4,
    /// <summary>The lock of commands and plugins.</summary>
    Admin = 8,
    Decontamination = 0x10,
    DecontaminationEvacuation = 0x20,
    Special = 0x40,
    NoPower = 0x80,
    Isolation = 0x100,
    Scp2176 = 0x200,
}

/// <summary>Whether a role change hands out the items of the role and moves the player.</summary>
[Flags]
public enum SpawnFlags : byte
{
    None = 0,
    Inventory = 1,
    SpawnPoint = 2,
    Intro = 4,
    All = 7,
}

/// <summary>The lines shown under the name of a player others look at.</summary>
[Flags]
public enum InfoArea : uint
{
    None = 0,
    Nickname = 1,
    Badge = 2,
    CustomInfo = 4,
    Role = 8,
    Unit = 0x10,
    PowerStatus = 0x20,
    All = 0x3f,
}

/// <summary>Whether a primitive can be seen and touched.</summary>
[Flags]
public enum PrimitiveFlags : byte
{
    None = 0,
    Collidable = 1,
    Visible = 2,
    All = 3,
}

/// <summary>One line of the menu, for <c>Settings.Define</c>.  <c></c><c> use slPlugin.Prelude.*;  let menu = vec![ Setting.Header("My plugin"), Setting.Keybind(1, "Use ability", 'g').hint("Heals everybody near you."), Setting.Buttons(2, "Join messages", "On", "Off"), ]; </c><c></c></summary>
public sealed partial record Setting
{
    public int Id { get; set; }
    public string Label { get; set; } = "";
    public string? Hint { get; set; }
    public SettingKind Kind { get; set; } = null!;
    internal static Setting Read(ref Reader r) => new()
    {
        Id = r.Int(),
        Label = r.Text(),
        Hint = (r.Bool() ? r.Text() : (string?)null),
        Kind = SettingKind.Read(ref r),
    };
    internal void Write(Writer w)
    {
        w.Int(Id);
        w.Text(Label);
        { if (Hint is { } v0) { w.Bool(true); w.Text(v0); } else { w.Bool(false); } }
        Kind.Write(w);
    }
}

/// <summary>The light of a light toy.</summary>
public sealed partial record Light
{
    public LightKind Kind { get; set; } = LightKind.Point;
    public Color Color { get; set; } = Color.White;
    public float Intensity { get; set; } = 1;
    public float Range { get; set; } = 10;
    public LightShadows Shadows { get; set; } = LightShadows.Hard;
    public float ShadowStrength { get; set; }
    /// <summary>The angles of the cone of a spot light, in degrees.</summary>
    public float SpotAngle { get; set; } = 30;
    public float InnerSpotAngle { get; set; }
    internal static Light Read(ref Reader r) => new()
    {
        Kind = (LightKind)r.UInt(),
        Color = r.Color(),
        Intensity = r.Float(),
        Range = r.Float(),
        Shadows = (LightShadows)r.UInt(),
        ShadowStrength = r.Float(),
        SpotAngle = r.Float(),
        InnerSpotAngle = r.Float(),
    };
    internal void Write(Writer w)
    {
        w.UInt((uint)Kind);
        w.Color(Color);
        w.Float(Intensity);
        w.Float(Range);
        w.UInt((uint)Shadows);
        w.Float(ShadowStrength);
        w.Float(SpotAngle);
        w.Float(InnerSpotAngle);
    }
}

/// <summary>What <c>Map.Raycast</c> ran into.</summary>
public sealed partial record RayHit
{
    public Vector3 Position { get; set; }
    public Vector3 Normal { get; set; }
    public float Distance { get; set; }
    internal static RayHit Read(ref Reader r) => new()
    {
        Position = r.Vector3(),
        Normal = r.Vector3(),
        Distance = r.Float(),
    };
    internal void Write(Writer w)
    {
        w.Vector3(Position);
        w.Vector3(Normal);
        w.Float(Distance);
    }
}

/// <summary>A ban of the ban lists.</summary>
public sealed partial record Ban
{
    public BanKind Kind { get; set; }
    /// <summary>The user id or the address.</summary>
    public string Id { get; set; } = "";
    public string Nickname { get; set; } = "";
    public string Issuer { get; set; } = "";
    public string Reason { get; set; } = "";
    /// <summary>The Unix times of the start and the end.</summary>
    public long Issued { get; set; }
    public long Expires { get; set; }
    internal static Ban Read(ref Reader r) => new()
    {
        Kind = (BanKind)r.UInt(),
        Id = r.Text(),
        Nickname = r.Text(),
        Issuer = r.Text(),
        Reason = r.Text(),
        Issued = r.Long(),
        Expires = r.Long(),
    };
    internal void Write(Writer w)
    {
        w.UInt((uint)Kind);
        w.Text(Id);
        w.Text(Nickname);
        w.Text(Issuer);
        w.Text(Reason);
        w.Long(Issued);
        w.Long(Expires);
    }
}

/// <summary>The numbers of <c>Round.Stats</c>.</summary>
public sealed partial record RoundStats
{
    public int Kills { get; set; }
    public int KillsByScps { get; set; }
    public int EscapedClassD { get; set; }
    public int EscapedScientists { get; set; }
    public int TurnedIntoZombies { get; set; }
    public int SurvivingScps { get; set; }
    internal static RoundStats Read(ref Reader r) => new()
    {
        Kills = r.Int(),
        KillsByScps = r.Int(),
        EscapedClassD = r.Int(),
        EscapedScientists = r.Int(),
        TurnedIntoZombies = r.Int(),
        SurvivingScps = r.Int(),
    };
    internal void Write(Writer w)
    {
        w.Int(Kills);
        w.Int(KillsByScps);
        w.Int(EscapedClassD);
        w.Int(EscapedScientists);
        w.Int(TurnedIntoZombies);
        w.Int(SurvivingScps);
    }
}

/// <summary>Damage a player takes.</summary>
public sealed partial record Damage
{
    public DamageKind Kind { get; set; } = DamageKind.Custom;
    /// <summary>The amount before armour and effects. -1 kills whatever the health is.</summary>
    public float Amount { get; set; }
    public Hitbox Hitbox { get; set; }
    public ItemType? Weapon { get; set; }
    /// <summary>A text that says what happened.</summary>
    public string Reason { get; set; } = "";
    internal static Damage Read(ref Reader r) => new()
    {
        Kind = (DamageKind)r.UInt(),
        Amount = r.Float(),
        Hitbox = (Hitbox)r.UInt(),
        Weapon = (r.Bool() ? (ItemType)((int)r.UInt() - 1) : (ItemType?)null),
        Reason = r.Text(),
    };
    internal void Write(Writer w)
    {
        w.UInt((uint)Kind);
        w.Float(Amount);
        w.UInt((uint)Hitbox);
        { if (Weapon is { } v0) { w.Bool(true); w.UInt((uint)((int)v0 + 1)); } else { w.Bool(false); } }
        w.Text(Reason);
    }
}
