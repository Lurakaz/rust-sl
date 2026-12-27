// What the generated classes can do on top of the calls of the server.
using System.Numerics;

namespace Patina;

public sealed partial class Player
{
    /// <summary>Everybody on the server, dummies too.</summary>
    public static List<Player> All => Server.Players;
    /// <summary>The players an argument of a command selects, like the game does it: ids (<c>2.5.7</c>), names, user ids or
    /// <c>*</c> for everybody.</summary>
    public static List<Player> Select(string text) => Server.Select(text);
    public static Player? ByUserId(string userId) => All.Find(p => p.UserId == userId);
    /// <summary>The display name, or the nickname.</summary>
    public string Name => DisplayName ?? Nickname;
    public Team Team => Role.GetTeam();
    public bool IsAlive => Role.IsAlive();
    public bool IsScp => Role.IsScp();
    public bool IsHuman => Role.IsHuman();
    public FacilityZone Zone => Room?.Zone ?? FacilityZone.None;
    /// <summary>The players watching this one.</summary>
    public List<Player> Spectators => All.FindAll(p => p.Spectating == this);
    /// <summary>Gives the role with its items, at its spawn point.</summary>
    public void SpawnAs(RoleTypeId role) => SetRole(role, RoleChangeReason.RemoteAdmin, SpawnFlags.All);
    /// <summary>Gives an item. Nothing happens if the inventory is full.</summary>
    public Item GiveItem(ItemType kind)
    {
        var serial = Server.NextSerial;
        Give(serial, kind);
        return new((uint)serial);
    }
    public bool HasItem(ItemType kind) => Items.Exists(i => i.Kind == kind);
    public float DistanceTo(Vector3 position) => Vector3.Distance(Position, position);
    /// <summary>Turns the player towards a point.</summary>
    public void LookAt(Vector3 point) => Look = Patina.Look.At(EyePosition, point);
    /// <summary>Adds a player controlled by the server.</summary>
    public static Player SpawnDummy(string name)
    {
        var id = Server.NextNetId;
        Server.SpawnDummy(id, name);
        return new((uint)id);
    }
    /// <summary>The nickname with the user id, for logs.</summary>
    public override string ToString() => $"{Nickname} ({UserId})";
}

public sealed partial class Pickup
{
    /// <summary>Puts an item in the world.</summary>
    public static Pickup Spawn(ItemType kind, Vector3 position, Quaternion? rotation = null)
    {
        var id = Server.NextNetId;
        Map.SpawnPickup(id, Server.NextSerial, kind, position, rotation ?? Quaternion.Identity);
        return new((uint)id);
    }
    /// <summary>Throws a live grenade, SCP-018 or SCP-2176. Without <paramref name="fuse"/>, in seconds, the usual time is
    /// used.</summary>
    public static Pickup Throw(ItemType kind, Vector3 position, Vector3 velocity, Player? owner = null, float? fuse = null)
    {
        var id = Server.NextNetId;
        Map.SpawnProjectile(id, Server.NextSerial, kind, position, velocity, owner, fuse);
        return new((uint)id);
    }
    public Room? Room => Map.GetRoomAt(Position);
}

public sealed partial class Door
{
    /// <summary>Opens a closed door and closes an open one.</summary>
    public void Toggle() => IsOpen = !IsOpen;
    public bool IsLocked => Locks != DoorLock.None;
}

public sealed partial class Room
{
    public static Room? ByName(RoomName name) => Map.Rooms.Find(r => r.Name == name);
    public List<Player> Players => Player.All.FindAll(p => p.Room == this);
    /// <summary>Turns a point relative to the room into one of the world, wherever the room is.</summary>
    public Vector3 ToWorld(Vector3 local) => Position + Rotation.Rotate(local);
}

public sealed partial class Ragdoll
{
    /// <summary>Leaves a body.</summary>
    public static Ragdoll Spawn(RoleTypeId role, string nickname, Vector3 position, Quaternion rotation, string reason)
    {
        var id = Server.NextNetId;
        Map.SpawnRagdoll(id, role, nickname, position, rotation, reason);
        return new((uint)id);
    }
}

public sealed partial class Toy
{
    public static Toy Spawn(ToyKind kind, Vector3 position, Quaternion? rotation = null, Vector3? scale = null)
    {
        var id = Server.NextNetId;
        Map.SpawnToy(id, kind, position, rotation ?? Quaternion.Identity, scale ?? Vector3.One);
        return new((uint)id);
    }
    /// <summary>A coloured shape players can touch.</summary>
    public static Toy Primitive(PrimitiveShape shape, Color color, Vector3 position, Vector3 scale) =>
        Spawn(new ToyKind.Primitive(shape, color, PrimitiveFlags.All), position, null, scale);
    public static Toy Light(Color color, float intensity, float range, Vector3 position) =>
        Spawn(new ToyKind.Light(new() { Color = color, Intensity = intensity, Range = range }), position);
    public static Toy Text(string text, Vector3 position, Quaternion rotation) =>
        Spawn(new ToyKind.Text(text, new(200, 50)), position, rotation);
}

public sealed partial record Setting
{
    private static Setting New(int id, string label, SettingKind kind, string? hint = null) =>
        new() { Id = id, Label = label, Kind = kind, Hint = hint };
    public static Setting Header(string label) => New(0, label, new SettingKind.Header());
    public static Setting Text(string text) => New(0, text, new SettingKind.Text());
    /// <summary><paramref name="key"/> is the key the player starts with: a letter or digit.</summary>
    public static Setting Keybind(int id, string label, char key, string? hint = null) =>
        // The KeyCodes of letters, digits and signs are their ASCII codes.
        New(id, label, new SettingKind.Keybind(char.IsAscii(key) ? char.ToLowerInvariant(key) : 0), hint);
    public static Setting Dropdown(int id, string label, IEnumerable<string> options, string? hint = null) =>
        New(id, label, new SettingKind.Dropdown([.. options]), hint);
    public static Setting Buttons(int id, string label, string a, string b, string? hint = null) =>
        New(id, label, new SettingKind.Buttons(a, b), hint);
    public static Setting Slider(int id, string label, float min, float max, float initial, string? hint = null) =>
        New(id, label, new SettingKind.Slider(initial, min, max, false), hint);
    public static Setting Input(int id, string label, int limit, string? hint = null) =>
        New(id, label, new SettingKind.Input(limit), hint);
    public static Setting Button(int id, string label, string text, string? hint = null) =>
        New(id, label, new SettingKind.Button(text, 0), hint);
}

public static class Roles
{
    public static Team GetTeam(this RoleTypeId role) => role switch
    {
        RoleTypeId.Scp173 or RoleTypeId.Scp106 or RoleTypeId.Scp049 or RoleTypeId.Scp079 or RoleTypeId.Scp096 or RoleTypeId.Scp0492
            or RoleTypeId.Scp939 or RoleTypeId.Scp3114 or RoleTypeId.Scp953 or RoleTypeId.ZombieFlamingo => Team.Scps,
        RoleTypeId.ClassD => Team.ClassD,
        RoleTypeId.Scientist => Team.Scientists,
        RoleTypeId.NtfSpecialist or RoleTypeId.NtfSergeant or RoleTypeId.NtfCaptain or RoleTypeId.NtfPrivate
            or RoleTypeId.FacilityGuard or RoleTypeId.NtfFlamingo => Team.FoundationForces,
        RoleTypeId.ChaosConscript or RoleTypeId.ChaosRifleman or RoleTypeId.ChaosMarauder or RoleTypeId.ChaosRepressor
            or RoleTypeId.ChaosFlamingo => Team.ChaosInsurgency,
        RoleTypeId.Tutorial or RoleTypeId.DrivableChaosCar => Team.OtherAlive,
        RoleTypeId.Flamingo or RoleTypeId.AlphaFlamingo => Team.Flamingos,
        _ => Team.Dead,
    };
    public static Faction GetFaction(this Team team) => team switch
    {
        Team.Scps => Faction.Scp,
        Team.Flamingos => Faction.Flamingos,
        Team.FoundationForces or Team.Scientists => Faction.FoundationStaff,
        Team.ChaosInsurgency or Team.ClassD => Faction.FoundationEnemy,
        _ => Faction.Unclassified,
    };
    public static Faction GetFaction(this RoleTypeId role) => role.GetTeam().GetFaction();
    public static bool IsAlive(this RoleTypeId role) => role.GetTeam() != Team.Dead;
    public static bool IsScp(this RoleTypeId role) => role.GetTeam() == Team.Scps;
    /// <summary>Alive and neither an SCP nor a flamingo.</summary>
    public static bool IsHuman(this RoleTypeId role) => role.GetTeam() is not (Team.Dead or Team.Scps or Team.Flamingos)
        && role is not (RoleTypeId.NtfFlamingo or RoleTypeId.ChaosFlamingo);
}

public static class Items
{
    public static bool IsAmmo(this ItemType item) =>
        item is ItemType.Ammo12gauge or ItemType.Ammo556x45 or ItemType.Ammo44cal or ItemType.Ammo762x39 or ItemType.Ammo9x19;
    public static bool IsArmor(this ItemType item) =>
        item is ItemType.ArmorLight or ItemType.ArmorCombat or ItemType.ArmorHeavy;
    public static bool IsKeycard(this ItemType item) =>
        item == ItemType.SurfaceAccessPass || item.ToString().StartsWith("Keycard", StringComparison.Ordinal);
    public static bool IsFirearm(this ItemType item) =>
        item == ItemType.ParticleDisruptor || item.ToString().StartsWith("Gun", StringComparison.Ordinal);
}

public sealed partial class PluginMessage
{
    /// <summary>The text of a message that <see cref="Server.Publish(string, string)"/> sent. Plugins in Rust read it as a
    /// <c>String</c>.</summary>
    public string Text => new Reader(Data).Text();
}
public static partial class Server
{
    /// <summary>Sends <see cref="PluginMessage"/> with a text to every plugin.</summary>
    public static void Publish(string topic, string text)
    {
        var w = new Writer();
        w.Text(text);
        Publish(topic, w.Written.ToArray());
    }
}
