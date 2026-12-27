// Written by `cargo run -p sl-csharp`. Do not change it by hand.
#nullable enable
using System;
using System.Collections.Generic;
using System.Numerics;

namespace Patina;

/// <summary>Somebody on the server: a player, a dummy or the server itself.</summary>
public sealed partial class Player : Handle
{
    internal Player(uint id) : base(id) { }
    /// <summary>False once the player has left.</summary>
    public bool IsOnline
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x723b9283, w); return r.Bool(); }
    }
    public bool IsDummy
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x41a00e66, w); return r.Bool(); }
    }
    /// <summary>Whether the player's account was checked, so <c>Player.UserId</c> can be trusted.</summary>
    public bool IsVerified
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x730322bc, w); return r.Bool(); }
    }
    /// <summary>The name of the account.</summary>
    public string Nickname
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x3ad122bc, w); return r.Text(); }
    }
    /// <summary>The name others see, if it is not the nickname.</summary>
    public string? DisplayName
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x360d5031, w); return (r.Bool() ? r.Text() : (string?)null); }
        set { var w = Wire.Args(); w.UInt(Id); { if (value is { } v0) { w.Bool(true); w.Text(v0); } else { w.Bool(false); } } Wire.Tell(0x0acabf7e, w); }
    }
    /// <summary>Like <c>76561198000000000@steam</c>. Empty until the player is verified.</summary>
    public string UserId
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xe91d1899, w); return r.Text(); }
    }
    /// <summary>The short number the Remote Admin panel shows.</summary>
    public int PlayerId
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x588c1d80, w); return r.Int(); }
    }
    public string IpAddress
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x2431a50a, w); return r.Text(); }
    }
    /// <summary>The round trip time in milliseconds.</summary>
    public int Ping
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x04c25a01, w); return (int)r.UInt(); }
    }
    /// <summary>Players who ask for this must not have anything about them stored.</summary>
    public bool DoNotTrack
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x6a820592, w); return r.Bool(); }
    }
    public bool IsNorthwoodStaff
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xe480f7f5, w); return r.Bool(); }
    }
    public RoleTypeId Role
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x3ab7513c, w); return (RoleTypeId)((int)r.UInt() - 1); }
    }
    /// <summary>Counts up with every role change of anybody.</summary>
    public int LifeId
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xaa472697, w); return r.Int(); }
    }
    /// <summary>The NTF unit, like <c>ALPHA-05</c>.</summary>
    public string? UnitName
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x3842449d, w); return (r.Bool() ? r.Text() : (string?)null); }
    }
    /// <summary>Why the player got the role.</summary>
    public RoleChangeReason RoleReason
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x12db5b64, w); return (RoleChangeReason)r.UInt(); }
    }
    public void SetRole(RoleTypeId role, RoleChangeReason reason, SpawnFlags flags)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)((int)role + 1)); w.UInt((uint)reason); w.Byte((byte)flags); Wire.Tell(0xb91ea181, w);
    }
    public float Health
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xb90af0e2, w); return r.Float(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Float(value); Wire.Tell(0xbf8b5b09, w); }
    }
    public float MaxHealth
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x167c2153, w); return r.Float(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Float(value); Wire.Tell(0x4aba50ae, w); }
    }
    /// <summary>Adds health up to the maximum.</summary>
    public void Heal(float amount)
    {
        var w = Wire.Args(); w.UInt(Id); w.Float(amount); Wire.Tell(0x5b9308a0, w);
    }
    /// <summary>Heals <c>perSecond</c> for a while.</summary>
    public void Regenerate(float perSecond, float seconds)
    {
        var w = Wire.Args(); w.UInt(Id); w.Float(perSecond); w.Float(seconds); Wire.Tell(0xc0c8d283, w);
    }
    public float ArtificialHealth
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xff8982b1, w); return r.Float(); }
    }
    public float MaxArtificialHealth
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xf456e8a6, w); return r.Float(); }
    }
    /// <summary>Adds a layer of artificial health. It loses <c>decay</c> per second, takes <c>efficacy</c> (0 to 1) of the damage and starts to decay after <c>sustain</c> seconds. A <c>persistent</c> layer stays when it is empty.</summary>
    public void AddArtificialHealth(float amount, float limit, float decay, float efficacy, float sustain, bool persistent = false)
    {
        var w = Wire.Args(); w.UInt(Id); w.Float(amount); w.Float(limit); w.Float(decay); w.Float(efficacy); w.Float(sustain); w.Bool(persistent); Wire.Tell(0xcc143b5d, w);
    }
    public void ClearArtificialHealth()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0x146f99e4, w);
    }
    public float HumeShield
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x63de6ecd, w); return r.Float(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Float(value); Wire.Tell(0x6032cf92, w); }
    }
    public float MaxHumeShield
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xea8caee2, w); return r.Float(); }
    }
    /// <summary>From 0 to 1.</summary>
    public float Stamina
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xb49faf83, w); return r.Float(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Float(value); Wire.Tell(0xef58b280, w); }
    }
    /// <summary>Hurts the player. The text shows on the death screen.</summary>
    public void Damage(float amount, string reason)
    {
        var w = Wire.Args(); w.UInt(Id); w.Float(amount); w.Text(reason); Wire.Tell(0x849616d6, w);
    }
    /// <summary>Hurts the player in the name of another one, who gets the kill.</summary>
    public void DamageBy(Player attacker, float amount)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt(attacker.Id); w.Float(amount); Wire.Tell(0xb6161f92, w);
    }
    public void Kill(string reason)
    {
        var w = Wire.Args(); w.UInt(Id); w.Text(reason); Wire.Tell(0xda51e264, w);
    }
    /// <summary>Kills without leaving a body or any items.</summary>
    public void Vaporize()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0xb1db6a11, w);
    }
    public Vector3 Position
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x022c2ee9, w); return r.Vector3(); }
    }
    public void Teleport(Vector3 position)
    {
        var w = Wire.Args(); w.UInt(Id); w.Vector3(position); Wire.Tell(0x7d06bdbf, w);
    }
    public Look Look
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xd693d6a5, w); return r.Look(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Look(value); Wire.Tell(0x7f9dec90, w); }
    }
    public Vector3 Velocity
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x60676565, w); return r.Vector3(); }
    }
    /// <summary>The eyes, from where the player looks and shoots.</summary>
    public Vector3 EyePosition
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xd1b98087, w); return r.Vector3(); }
    }
    public MovementState Movement
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x65296af6, w); return (MovementState)r.UInt(); }
    }
    public void Jump(float strength)
    {
        var w = Wire.Args(); w.UInt(Id); w.Float(strength); Wire.Tell(0x7df58062, w);
    }
    /// <summary>-19.6 down is normal.</summary>
    public Vector3 Gravity
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x61b3c01c, w); return r.Vector3(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Vector3(value); Wire.Tell(0x12b9e6f1, w); }
    }
    public Vector3 Scale
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xfca7cfdc, w); return r.Vector3(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Vector3(value); Wire.Tell(0x16c60419, w); }
    }
    public Room? Room
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x41bf0eb4, w); return (r.Bool() ? new Room(r.UInt()) : (Room?)null); }
    }
    public Elevator? Elevator
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x92844e06, w); return (r.Bool() ? new Elevator(r.UInt()) : (Elevator?)null); }
    }
    public List<Item> Items
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xa2e9a3ba, w); return r.List(static (ref Reader r) => new Item(r.UInt())); }
    }
    public Item? HeldItem
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x477e9cf8, w); return (r.Bool() ? new Item(r.UInt()) : (Item?)null); }
    }
    /// <summary>Takes an item in the hands, or puts it away.</summary>
    public void Hold(Item? item)
    {
        var w = Wire.Args(); w.UInt(Id); { if (item is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } } Wire.Tell(0x6cdd4520, w);
    }
    public void Give(int serial, ItemType kind)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)Math.Clamp(serial, 0, 0xffff)); w.UInt((uint)((int)kind + 1)); Wire.Tell(0x11db265d, w);
    }
    public int GetAmmo(ItemType kind)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)((int)kind + 1)); var r = Wire.Ask(0x88667e40, w); return (int)r.UInt();
    }
    public void SetAmmo(ItemType kind, int amount)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)((int)kind + 1)); w.UInt((uint)Math.Clamp(amount, 0, 0xffff)); Wire.Tell(0x175bcdaf, w);
    }
    public void AddAmmo(ItemType kind, int amount)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)((int)kind + 1)); w.UInt((uint)Math.Clamp(amount, 0, 0xffff)); Wire.Tell(0x693e97e0, w);
    }
    public void DropAmmo(ItemType kind, int amount)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)((int)kind + 1)); w.UInt((uint)Math.Clamp(amount, 0, 0xffff)); Wire.Tell(0x37a2aea2, w);
    }
    public void GiveCandy(Candy candy)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)candy); Wire.Tell(0x1d650283, w);
    }
    /// <summary>Drops every item and all ammo.</summary>
    public void DropEverything()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0x85a03b26, w);
    }
    public void ClearItems()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0x718f56fb, w);
    }
    public void ClearAmmo()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0x0c97f3dd, w);
    }
    /// <summary>The intensity of a status effect, 0 if it is off.</summary>
    public int GetEffect(Effect effect)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)effect); var r = Wire.Ask(0x51380fb6, w); return (int)r.Byte();
    }
    /// <summary>The seconds left, 0 if the effect has no end.</summary>
    public float GetEffectTimeLeft(Effect effect)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)effect); var r = Wire.Ask(0x94ec0eba, w); return r.Float();
    }
    public List<(Effect, int)> Effects
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x64b99d84, w); return r.List(static (ref Reader r) => ((Effect)r.UInt(), (int)r.Byte())); }
    }
    /// <summary>Sets a status effect. 0 seconds last until it is disabled.</summary>
    public void EnableEffect(Effect effect, int intensity, float seconds)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)effect); w.Byte((byte)Math.Clamp(intensity, 0, 0xff)); w.Float(seconds); Wire.Tell(0x69660cf9, w);
    }
    public void DisableEffect(Effect effect)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)effect); Wire.Tell(0x9b4f2a1c, w);
    }
    public void ClearEffects()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0xf9356aad, w);
    }
    /// <summary>Shows a text at the top of the screen.</summary>
    public void Broadcast(string text, int seconds, bool clearPrevious = false)
    {
        var w = Wire.Args(); w.UInt(Id); w.Text(text); w.UInt((uint)Math.Clamp(seconds, 0, 0xffff)); w.Bool(clearPrevious); Wire.Tell(0xa893e3e9, w);
    }
    public void ClearBroadcasts()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0xcbf12af7, w);
    }
    /// <summary>Shows a text in the lower half of the screen. A new hint replaces the last one.</summary>
    public void Hint(string text, float seconds)
    {
        var w = Wire.Args(); w.UInt(Id); w.Text(text); w.Float(seconds); Wire.Tell(0x488b3b3c, w);
    }
    /// <summary>Prints a line in the console of the player (the key under Esc).</summary>
    public void ConsoleMessage(string text, string color)
    {
        var w = Wire.Args(); w.UInt(Id); w.Text(text); w.Text(color); Wire.Tell(0xe8288d82, w);
    }
    /// <summary>Prints a line in the player's Remote Admin panel.</summary>
    public void AdminMessage(string text, bool success = true)
    {
        var w = Wire.Args(); w.UInt(Id); w.Text(text); w.Bool(success); Wire.Tell(0x21d55899, w);
    }
    /// <summary>Shows a hit marker. 1 is the usual size.</summary>
    public void Hitmarker(float size)
    {
        var w = Wire.Args(); w.UInt(Id); w.Float(size); Wire.Tell(0x9f945809, w);
    }
    public void Kick(string reason)
    {
        var w = Wire.Args(); w.UInt(Id); w.Text(reason); Wire.Tell(0xb6650572, w);
    }
    /// <summary>Bans the account and the address, and kicks the player.</summary>
    public void Ban(long seconds, string reason)
    {
        var w = Wire.Args(); w.UInt(Id); w.ULong((ulong)seconds); w.Text(reason); Wire.Tell(0x2f81dc3c, w);
    }
    /// <summary>Closes the connection with a text.</summary>
    public void Disconnect(string reason)
    {
        var w = Wire.Args(); w.UInt(Id); w.Text(reason); Wire.Tell(0x653f80aa, w);
    }
    /// <summary>Sends the player to another port of the same address.</summary>
    public void Redirect(int port)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)Math.Clamp(port, 0, 0xffff)); Wire.Tell(0x70f8827d, w);
    }
    public void Reconnect(float afterSeconds)
    {
        var w = Wire.Args(); w.UInt(Id); w.Float(afterSeconds); Wire.Tell(0xbe3772df, w);
    }
    public bool IsMuted
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x0016fb85, w); return r.Bool(); }
    }
    public bool IsIntercomMuted
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x4a87c957, w); return r.Bool(); }
    }
    /// <summary>Mutes the voice of the player. A <c>lasting</c> mute is saved in the mute file.</summary>
    public void SetMuted(bool muted, bool lasting = false)
    {
        var w = Wire.Args(); w.UInt(Id); w.Bool(muted); w.Bool(lasting); Wire.Tell(0xd26c7929, w);
    }
    public void SetIntercomMuted(bool muted, bool lasting = false)
    {
        var w = Wire.Args(); w.UInt(Id); w.Bool(muted); w.Bool(lasting); Wire.Tell(0x7b4da367, w);
    }
    public bool IsSpeaking
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xd3bf28b6, w); return r.Bool(); }
    }
    /// <summary>Lets everybody hear the player.</summary>
    public void SetGlobalVoice(bool enabled)
    {
        var w = Wire.Args(); w.UInt(Id); w.Bool(enabled); Wire.Tell(0xea4acbdc, w);
    }
    /// <summary>Whether the hands are tied.</summary>
    public bool IsCuffed
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x1eaa7309, w); return r.Bool(); }
    }
    public Player? CuffedBy
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x5c7570ae, w); return (r.Bool() ? new Player(r.UInt()) : (Player?)null); }
    }
    public void Cuff(Player? by = null)
    {
        var w = Wire.Args(); w.UInt(Id); { if (by is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } } Wire.Tell(0x28eddced, w);
    }
    public void Uncuff()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0x60ac625e, w);
    }
    public bool GodMode
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x3cc65a71, w); return r.Bool(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Bool(value); Wire.Tell(0x2c2c1356, w); }
    }
    /// <summary>Bypass mode opens every door.</summary>
    public bool BypassMode
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x5b47ebb3, w); return r.Bool(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Bool(value); Wire.Tell(0x2c7b025e, w); }
    }
    /// <summary>Whether the player may use noclip.</summary>
    public bool CanNoclip
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x2dfc6dc3, w); return r.Bool(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Bool(value); Wire.Tell(0x9cc0cc40, w); }
    }
    public bool IsNoclipping
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x9171b319, w); return r.Bool(); }
    }
    public bool Overwatch
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x9031b6c8, w); return r.Bool(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Bool(value); Wire.Tell(0xa261a827, w); }
    }
    public bool CanBeSpectated
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xf50abb15, w); return r.Bool(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Bool(value); Wire.Tell(0x9dd59639, w); }
    }
    /// <summary>Who a dead player is watching.</summary>
    public Player? Spectating
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x15c217f9, w); return (r.Bool() ? new Player(r.UInt()) : (Player?)null); }
    }
    /// <summary>The group of the player in the Remote Admin config. Gives the player a group of the Remote Admin config until they leave.</summary>
    public string? Group
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x9be41a46, w); return (r.Bool() ? r.Text() : (string?)null); }
        set { var w = Wire.Args(); w.UInt(Id); { if (value is { } v0) { w.Bool(true); w.Text(v0); } else { w.Bool(false); } } Wire.Tell(0xff9a8929, w); }
    }
    /// <summary>The text and the colour of the badge others see.</summary>
    public (string, string)? Badge
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xf89511b0, w); return (r.Bool() ? (r.Text(), r.Text()) : ((string, string)?)null); }
    }
    public void SetBadge(string text, string color)
    {
        var w = Wire.Args(); w.UInt(Id); w.Text(text); w.Text(color); Wire.Tell(0x15eff823, w);
    }
    /// <summary>Whether the player's group has a permission of the Remote Admin panel.</summary>
    public bool HasAdminPermission(Permission permission)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)permission); var r = Wire.Ask(0xbc702924, w); return r.Bool();
    }
    /// <summary>Whether <c>permissions.toml</c> gives the player's group a plugin permission.</summary>
    public bool HasPermission(string permission)
    {
        var w = Wire.Args(); w.UInt(Id); w.Text(permission); var r = Wire.Ask(0xe126f94a, w); return r.Bool();
    }
    /// <summary>The line under the name.</summary>
    public string? CustomInfo
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x2c653acd, w); return (r.Bool() ? r.Text() : (string?)null); }
        set { var w = Wire.Args(); w.UInt(Id); { if (value is { } v0) { w.Bool(true); w.Text(v0); } else { w.Bool(false); } } Wire.Tell(0xcab2f944, w); }
    }
    public InfoArea InfoArea
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xc244498c, w); return (InfoArea)r.UInt(); }
        set { var w = Wire.Args(); w.UInt(Id); w.UInt((uint)value); Wire.Tell(0xa26f07f5, w); }
    }
    public void SetEmotion(Emotion emotion)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)emotion); Wire.Tell(0x02c76702, w);
    }
    public void GrantAchievement(Achievement achievement)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)achievement); Wire.Tell(0xc3a36c50, w);
    }
    /// <summary>Sends the settings of <c>Settings.Define</c> again, for a player who needs others.</summary>
    public void SendSettings(IReadOnlyList<Setting> entries)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)entries.Count); foreach (var v0 in entries) { v0.Write(w); } Wire.Tell(0xf0ec164f, w);
    }
    /// <summary>Sends the bytes of a Mirror message, for what this API does not cover.</summary>
    public void SendRaw(int message, byte[] payload)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)Math.Clamp(message, 0, 0xffff)); w.Bytes(payload); Wire.Tell(0x6cb79df3, w);
    }
    /// <summary>The look of a dummy, which plugins control.</summary>
    public void DummyLook(Look look)
    {
        var w = Wire.Args(); w.UInt(Id); w.Look(look); Wire.Tell(0x993c7d10, w);
    }
    /// <summary>Makes a dummy walk <c>forward</c> and <c>right</c> metres per second, until told to stop.</summary>
    public void DummyWalk(float forward, float right)
    {
        var w = Wire.Args(); w.UInt(Id); w.Float(forward); w.Float(right); Wire.Tell(0x1620e655, w);
    }
    /// <summary>Does one of <c>Player.DummyActions</c>.</summary>
    public void DummyAction(string name)
    {
        var w = Wire.Args(); w.UInt(Id); w.Text(name); Wire.Tell(0x916b1061, w);
    }
    public List<string> DummyActions
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x19e2e8c0, w); return r.List(static (ref Reader r) => r.Text()); }
    }
}

/// <summary>An item in the inventory of a player. The number is its serial, which it keeps when it is dropped.</summary>
public sealed partial class Item : Handle
{
    internal Item(uint id) : base(id) { }
    public bool Exists
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xb497803f, w); return r.Bool(); }
    }
    public ItemType Kind
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x469887de, w); return (ItemType)((int)r.UInt() - 1); }
    }
    public Player? Owner
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xba5ccdc4, w); return (r.Bool() ? new Player(r.UInt()) : (Player?)null); }
    }
    public bool IsHeld
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x6e3d41b9, w); return r.Bool(); }
    }
    /// <summary>Takes the item away.</summary>
    public void Remove()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0xe96f23e3, w);
    }
    /// <summary>Drops the item where its owner stands.</summary>
    public void Drop()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0x31066b6a, w);
    }
    /// <summary>The rounds in the magazine, without the ones in the chamber.</summary>
    public int Magazine
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x46b30adb, w); return (int)r.UInt(); }
        set { var w = Wire.Args(); w.UInt(Id); w.UInt((uint)Math.Clamp(value, 0, 0xffff)); Wire.Tell(0x1b878f1c, w); }
    }
    public int MagazineSize
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xaf4785d7, w); return (int)r.UInt(); }
    }
    public int Chambered
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x098a0404, w); return (int)r.UInt(); }
    }
    /// <summary>The attachments of a firearm as the number the game uses.</summary>
    public int Attachments
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xfef0e061, w); return (int)r.UInt(); }
        set { var w = Wire.Args(); w.UInt(Id); w.UInt((uint)value); Wire.Tell(0x77db15f4, w); }
    }
    /// <summary>The battery of a radio, from 0 to 100.</summary>
    public int Battery
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xc96995bf, w); return (int)r.Byte(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Byte((byte)Math.Clamp(value, 0, 0xff)); Wire.Tell(0x2132ef48, w); }
    }
    /// <summary>The energy of a Micro H.I.D., from 0 to 1.</summary>
    public float Energy
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x899fbf7e, w); return r.Float(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Float(value); Wire.Tell(0x1a793865, w); }
    }
    public List<Candy> Candies
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x9f47aea9, w); return r.List(static (ref Reader r) => (Candy)r.UInt()); }
        set { var w = Wire.Args(); w.UInt(Id); w.UInt((uint)value.Count); foreach (var v0 in value) { w.UInt((uint)v0); } Wire.Tell(0x6e1d7c72, w); }
    }
    public DoorPermissions KeycardPermissions
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xda685687, w); return (DoorPermissions)r.UInt(); }
    }
    /// <summary>How much of the armour the bullets of a firearm ignore, from 0 to 1. Attachments do not count.</summary>
    public float Penetration
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xc3cc9075, w); return r.Float(); }
    }
}

/// <summary>An item on the floor, in the air or in a locker.</summary>
public sealed partial class Pickup : Handle
{
    internal Pickup(uint id) : base(id) { }
    public bool Exists
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x5d251b12, w); return r.Bool(); }
    }
    public ItemType Kind
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xa82c1243, w); return (ItemType)((int)r.UInt() - 1); }
    }
    /// <summary>The item it becomes when somebody takes it.</summary>
    public Item Item
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x1cb8cbbe, w); return new Item(r.UInt()); }
    }
    public Vector3 Position
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x1632ba16, w); return r.Vector3(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Vector3(value); Wire.Tell(0xb89a4bf5, w); }
    }
    public Quaternion Rotation
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xb139906f, w); return r.Quaternion(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Quaternion(value); Wire.Tell(0x5f024a3a, w); }
    }
    public void SetVelocity(Vector3 velocity, Vector3 spin)
    {
        var w = Wire.Args(); w.UInt(Id); w.Vector3(velocity); w.Vector3(spin); Wire.Tell(0x2fecb46e, w);
    }
    public Player? PreviousOwner
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x91053edb, w); return (r.Bool() ? new Player(r.UInt()) : (Player?)null); }
    }
    /// <summary>Nobody can take a locked pickup.</summary>
    public bool IsLocked
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x5302f14b, w); return r.Bool(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Bool(value); Wire.Tell(0xac0eb84d, w); }
    }
    /// <summary>Whether somebody is picking it up.</summary>
    public bool IsInUse
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xeb8c2b62, w); return r.Bool(); }
    }
    /// <summary>Whether it is a grenade or another projectile about to go off.</summary>
    public bool IsLive
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x37f0e977, w); return r.Bool(); }
    }
    /// <summary>Breaks SCP-244 or SCP-2176, as if it had fallen hard.</summary>
    public void Shatter()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0x8e08ebdd, w);
    }
    /// <summary>The amount in an ammo box.</summary>
    public int Ammo
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x0036c63c, w); return (int)r.UInt(); }
        set { var w = Wire.Args(); w.UInt(Id); w.UInt((uint)Math.Clamp(value, 0, 0xffff)); Wire.Tell(0x74d7c645, w); }
    }
    public void Destroy()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0x1ec9dcfe, w);
    }
}

/// <summary>A door, gate or checkpoint.</summary>
public sealed partial class Door : Handle
{
    internal Door(uint id) : base(id) { }
    public bool Exists
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xbb20f95e, w); return r.Bool(); }
    }
    /// <summary>The name for commands, like <c>GATE_B</c>. Most doors have none.</summary>
    public string? Name
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xf6e1d5d9, w); return (r.Bool() ? r.Text() : (string?)null); }
    }
    public DoorKind Kind
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x98afbf8a, w); return (DoorKind)r.UInt(); }
    }
    public Vector3 Position
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xce589b3a, w); return r.Vector3(); }
    }
    public List<Room> Rooms
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x42a72485, w); return r.List(static (ref Reader r) => new Room(r.UInt())); }
    }
    public FacilityZone Zone
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x34ca2ccb, w); return (FacilityZone)r.UInt(); }
    }
    public bool IsOpen
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x3eabac71, w); return r.Bool(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Bool(value); Wire.Tell(0x06bdf14b, w); }
    }
    /// <summary>From 0, closed, to 1, open.</summary>
    public float Openness
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x28cf78b0, w); return r.Float(); }
    }
    public DoorLock Locks
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xa7d114ef, w); return (DoorLock)r.UInt(); }
    }
    /// <summary>Whether the game takes a press of its buttons right now: it has to be whole, and done with its last movement. Locks and permissions do not count. Like in the game, this stays true until the next frame when something moves the door. If two things can happen in one frame, compare <c>Door.Openness</c> with <c>Door.IsOpen</c> too.</summary>
    public bool CanInteract
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x530f5bc7, w); return r.Bool(); }
    }
    /// <summary>Adds a reason to be locked.</summary>
    public void Lock(DoorLock reason)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)reason); Wire.Tell(0xc047421e, w);
    }
    /// <summary>Lifts a reason to be locked. The door unlocks when none is left.</summary>
    public void Unlock(DoorLock reason)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)reason); Wire.Tell(0x93c720ef, w);
    }
    public DoorPermissions Permissions
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xbbcf56b4, w); return (DoorPermissions)r.UInt(); }
    }
    /// <summary>Whether a card needs every permission, not just one.</summary>
    public bool NeedsAllPermissions
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xcf1dd572, w); return r.Bool(); }
    }
    public void SetPermissions(DoorPermissions permissions, bool needAll = false)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)permissions); w.Bool(needAll); Wire.Tell(0x1489bcb7, w);
    }
    /// <summary>What a breakable door has left, 0 for others.</summary>
    public float Health
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xe757bda7, w); return r.Float(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Float(value); Wire.Tell(0x327ab482, w); }
    }
    public bool IsDestroyed
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xd29b24ca, w); return r.Bool(); }
    }
    public void Destroy()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0xebb951fa, w);
    }
    public void Repair()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0xd3cf0167, w);
    }
    /// <summary>Opens a gate the way SCP-096 does.</summary>
    public void Pry()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0xa50b560d, w);
    }
    /// <summary>Plays the sound and the lights of a refused card.</summary>
    public void PlayDenied()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0x41d0b1a4, w);
    }
}

/// <summary>A lift.</summary>
public sealed partial class Elevator : Handle
{
    internal Elevator(uint id) : base(id) { }
    public bool Exists
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xc28db1b0, w); return r.Bool(); }
    }
    public ElevatorGroup Group
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x4b67d5be, w); return (ElevatorGroup)r.UInt(); }
    }
    public Vector3 Position
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x3b34b5d4, w); return r.Vector3(); }
    }
    public int Level
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xe77f34f2, w); return (int)r.UInt(); }
    }
    public int Levels
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xabec390b, w); return (int)r.UInt(); }
    }
    public ElevatorSequence Sequence
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x314bbb66, w); return (ElevatorSequence)r.UInt(); }
    }
    public bool IsReady
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x59b82d74, w); return r.Bool(); }
    }
    /// <summary>Sends the lift to a level, after the ride it is on.</summary>
    public void Send(int level)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)level); Wire.Tell(0xb3dc9070, w);
    }
    public DoorLock Locks
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xec455b41, w); return (DoorLock)r.UInt(); }
    }
    public void Lock(DoorLock reason)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)reason); Wire.Tell(0x0f6ae06c, w);
    }
    public void Unlock(DoorLock reason)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)reason); Wire.Tell(0x9a71dc21, w);
    }
}

public sealed partial class Room : Handle
{
    internal Room(uint id) : base(id) { }
    public bool Exists
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x3103cc1b, w); return r.Bool(); }
    }
    public RoomName Name
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x8127ebd4, w); return (RoomName)r.UInt(); }
    }
    public RoomShape Shape
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xf286d0be, w); return (RoomShape)r.UInt(); }
    }
    public FacilityZone Zone
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xd67b2ff6, w); return (FacilityZone)r.UInt(); }
    }
    public Vector3 Position
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x8df02427, w); return r.Vector3(); }
    }
    public Quaternion Rotation
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x48746b26, w); return r.Quaternion(); }
    }
    public List<Door> Doors
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xa8723f06, w); return r.List(static (ref Reader r) => new Door(r.UInt())); }
    }
    public bool IsDark
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x4f06f172, w); return r.Bool(); }
    }
    /// <summary>Turns the lights off for a while. 0 turns them back on.</summary>
    public void BlackOut(float seconds)
    {
        var w = Wire.Args(); w.UInt(Id); w.Float(seconds); Wire.Tell(0x8a53d7c8, w);
    }
    /// <summary>Colours the lights, or gives them back their own colour.</summary>
    public void SetLightColor(Color? color)
    {
        var w = Wire.Args(); w.UInt(Id); { if (color is { } v0) { w.Bool(true); w.Color(v0); } else { w.Bool(false); } } Wire.Tell(0x42a7f830, w);
    }
}

/// <summary>A generator of the heavy containment zone.</summary>
public sealed partial class Generator : Handle
{
    internal Generator(uint id) : base(id) { }
    public bool Exists
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x58708073, w); return r.Bool(); }
    }
    public Vector3 Position
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x604b059f, w); return r.Vector3(); }
    }
    public Room? Room
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xd0e6952e, w); return (r.Bool() ? new Room(r.UInt()) : (Room?)null); }
    }
    public bool IsUnlocked
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x5fec3377, w); return r.Bool(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Bool(value); Wire.Tell(0xe0fce15f, w); }
    }
    public bool IsOpen
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xf09c65e6, w); return r.Bool(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Bool(value); Wire.Tell(0x506c5d4c, w); }
    }
    public bool IsActivating
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x3779a784, w); return r.Bool(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Bool(value); Wire.Tell(0xdb1946c6, w); }
    }
    public bool IsEngaged
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x8745ee25, w); return r.Bool(); }
    }
    /// <summary>Finishes the activation.</summary>
    public void Engage()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0xa013f0c0, w);
    }
    /// <summary>The seconds until it engages, while it is activating.</summary>
    public float TimeLeft
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x119e7b33, w); return r.Float(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Float(value); Wire.Tell(0xe876014c, w); }
    }
}

/// <summary>A Tesla gate.</summary>
public sealed partial class Tesla : Handle
{
    internal Tesla(uint id) : base(id) { }
    public bool Exists
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x097af929, w); return r.Bool(); }
    }
    public Vector3 Position
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x798cf50d, w); return r.Vector3(); }
    }
    public Room? Room
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x4469d308, w); return (r.Bool() ? new Room(r.UInt()) : (Room?)null); }
    }
    /// <summary>Whether it is charging or shocking.</summary>
    public bool IsShocking
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x4ca65112, w); return r.Bool(); }
    }
    public void Trigger()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0x51c47ff9, w);
    }
    /// <summary>Turns the gate off for a while.</summary>
    public void Disable(float seconds)
    {
        var w = Wire.Args(); w.UInt(Id); w.Float(seconds); Wire.Tell(0x98133b36, w);
    }
}

/// <summary>A locker, cabinet or pedestal. Its doors are counted from 0.</summary>
public sealed partial class Locker : Handle
{
    internal Locker(uint id) : base(id) { }
    public bool Exists
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x1a817c62, w); return r.Bool(); }
    }
    public Vector3 Position
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xd94df946, w); return r.Vector3(); }
    }
    public Room? Room
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x4e727ce3, w); return (r.Bool() ? new Room(r.UInt()) : (Room?)null); }
    }
    public LockerKind Kind
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xf6ee0caa, w); return (LockerKind)r.UInt(); }
    }
    public int Chambers
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x7cabecb1, w); return (int)r.UInt(); }
    }
    public bool IsOpen(int chamber)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)chamber); var r = Wire.Ask(0x56d5130f, w); return r.Bool();
    }
    public void SetOpen(int chamber, bool open)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)chamber); w.Bool(open); Wire.Tell(0xb3e8482d, w);
    }
    /// <summary>Whether this chamber has a door, and it is done with its last movement.</summary>
    public bool CanInteract(int chamber)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)chamber); var r = Wire.Ask(0x0d5e16c5, w); return r.Bool();
    }
    /// <summary>Plays the sound and the lights of a refused card.</summary>
    public void PlayDenied(int chamber)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)chamber); Wire.Tell(0x329a7546, w);
    }
    public DoorPermissions GetPermissions(int chamber)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)chamber); var r = Wire.Ask(0x77bc41f6, w); return (DoorPermissions)r.UInt();
    }
    /// <summary>The pickups inside a chamber.</summary>
    public List<Pickup> GetContents(int chamber)
    {
        var w = Wire.Args(); w.UInt(Id); w.UInt((uint)chamber); var r = Wire.Ask(0x63340ac2, w); return r.List(static (ref Reader r) => new Pickup(r.UInt()));
    }
}

/// <summary>A body.</summary>
public sealed partial class Ragdoll : Handle
{
    internal Ragdoll(uint id) : base(id) { }
    public bool Exists
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xcd6bf275, w); return r.Bool(); }
    }
    public string Nickname
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xd0298134, w); return r.Text(); }
    }
    public RoleTypeId Role
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x4b1afe64, w); return (RoleTypeId)((int)r.UInt() - 1); }
    }
    public Vector3 Position
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xcb503ca1, w); return r.Vector3(); }
    }
    /// <summary>The player who died, if they are still here.</summary>
    public Player? Owner
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xe6885106, w); return (r.Bool() ? new Player(r.UInt()) : (Player?)null); }
    }
    /// <summary>What killed them.</summary>
    public DamageKind Cause
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xeb7d2a99, w); return (DamageKind)r.UInt(); }
    }
    /// <summary>The seconds since the death.</summary>
    public float Age
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x907f555d, w); return r.Float(); }
    }
    public void Destroy()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0x66c1bdcf, w);
    }
}

/// <summary>A pane of glass.</summary>
public sealed partial class Window : Handle
{
    internal Window(uint id) : base(id) { }
    public bool Exists
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x80cbe61a, w); return r.Bool(); }
    }
    public Vector3 Position
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x70ed483e, w); return r.Vector3(); }
    }
    public float Health
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xf28e6e43, w); return r.Float(); }
    }
    public bool IsBroken
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x5c989e68, w); return r.Bool(); }
    }
    public void Damage(float amount)
    {
        var w = Wire.Args(); w.UInt(Id); w.Float(amount); Wire.Tell(0x7ec7af48, w);
    }
}

/// <summary>A camera of SCP-079.</summary>
public sealed partial class Camera : Handle
{
    internal Camera(uint id) : base(id) { }
    public bool Exists
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xf3b867b7, w); return r.Bool(); }
    }
    public string Label
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x03a178cc, w); return r.Text(); }
    }
    public Vector3 Position
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x50dc0a9b, w); return r.Vector3(); }
    }
    public Room? Room
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x4b5509ca, w); return (r.Bool() ? new Room(r.UInt()) : (Room?)null); }
    }
    /// <summary>The computers that look through it.</summary>
    public List<Player> Users
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xeba92e06, w); return r.List(static (ref Reader r) => new Player(r.UInt())); }
    }
}

/// <summary>An object only plugins and admins place. See <c>toys</c>.</summary>
public sealed partial class Toy : Handle
{
    internal Toy(uint id) : base(id) { }
    public bool Exists
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x14d721c0, w); return r.Bool(); }
    }
    public Vector3 Position
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x59be4ac4, w); return r.Vector3(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Vector3(value); Wire.Tell(0x9033f03f, w); }
    }
    public Quaternion Rotation
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x23cb9859, w); return r.Quaternion(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Quaternion(value); Wire.Tell(0x9e2955b0, w); }
    }
    public Vector3 Scale
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x77a5e7db, w); return r.Vector3(); }
        set { var w = Wire.Args(); w.UInt(Id); w.Vector3(value); Wire.Tell(0xae36e98c, w); }
    }
    /// <summary>How smoothly clients follow changes: 0 jumps, 60 is smooth and 255 slow.</summary>
    public void SetSmoothing(int value)
    {
        var w = Wire.Args(); w.UInt(Id); w.Byte((byte)Math.Clamp(value, 0, 0xff)); Wire.Tell(0xc5a5d842, w);
    }
    public ToyKind? Kind
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x0a40b059, w); return (r.Bool() ? ToyKind.Read(ref r) : (ToyKind?)null); }
    }
    /// <summary>Changes what the toy looks like. The kind must stay the same.</summary>
    public void SetKind(ToyKind kind)
    {
        var w = Wire.Args(); w.UInt(Id); kind.Write(w); Wire.Tell(0x5725152d, w);
    }
    public void Destroy()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0x2f71c118, w);
    }
}

/// <summary>A hazard on the floor, like the tantrum of SCP-173.</summary>
public sealed partial class Hazard : Handle
{
    internal Hazard(uint id) : base(id) { }
    public bool Exists
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xf26fd28a, w); return r.Bool(); }
    }
    public HazardKind Kind
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0xf6f5674e, w); return (HazardKind)r.UInt(); }
    }
    public Vector3 Position
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x235daa4e, w); return r.Vector3(); }
    }
    public Player? Owner
    {
        get { var w = Wire.Args(); w.UInt(Id); var r = Wire.Ask(0x81e18ad3, w); return (r.Bool() ? new Player(r.UInt()) : (Player?)null); }
    }
    public void Destroy()
    {
        var w = Wire.Args(); w.UInt(Id); Wire.Tell(0x073c2ff6, w);
    }
}

/// <summary>The server itself.</summary>
public static partial class Server
{
    public static string Name
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x43c66633, w); return r.Text(); }
    }
    public static int Port
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x7b377c6a, w); return (int)r.UInt(); }
    }
    /// <summary>The address found at the start, or an empty text.</summary>
    public static string IpAddress
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x16343fce, w); return r.Text(); }
    }
    public static int MaxPlayers
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xf521962c, w); return (int)r.UInt(); }
    }
    /// <summary>Everybody on the server but the server itself, dummies included.</summary>
    public static List<Player> Players
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x660c4622, w); return r.List(static (ref Reader r) => new Player(r.UInt())); }
    }
    /// <summary>The frames per second right now.</summary>
    public static float Tps
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x3989da5b, w); return r.Float(); }
    }
    /// <summary>Seconds since the server started.</summary>
    public static double Uptime
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xeb870a4b, w); return r.Double(); }
    }
    public static bool FriendlyFire
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x328553e9, w); return r.Bool(); }
        set { var w = Wire.Args(); w.Bool(value); Wire.Tell(0x177a4fe8, w); }
    }
    /// <summary>Runs a command as the server console, like <c>forcerole 2 0</c>. The answer goes to the console, and to <c>CommandExecuted</c>.</summary>
    public static void RunCommand(string line)
    {
        var w = Wire.Args(); w.Text(line); Wire.Tell(0x41d5ae45, w);
    }
    /// <summary>Restarts the process once the round is over (or now).</summary>
    public static void Restart(bool now)
    {
        var w = Wire.Args(); w.Bool(now); Wire.Tell(0xa4f74e18, w);
    }
    public static void Shutdown()
    {
        var w = Wire.Args(); Wire.Tell(0x95a4e5fb, w);
    }
    /// <summary>Shows a text to everybody.</summary>
    public static void Broadcast(string text, int seconds, bool clearPrevious = false)
    {
        var w = Wire.Args(); w.Text(text); w.UInt((uint)Math.Clamp(seconds, 0, 0xffff)); w.Bool(clearPrevious); Wire.Tell(0x2faf07f5, w);
    }
    public static void ClearBroadcasts()
    {
        var w = Wire.Args(); Wire.Tell(0x19c1a833, w);
    }
    /// <summary>Writes in the chat of the admins.</summary>
    public static void AdminChat(string text)
    {
        var w = Wire.Args(); w.Text(text); Wire.Tell(0xea4972de, w);
    }
    public static List<Ban> Bans
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xfa66406c, w); return r.List(static (ref Reader r) => Ban.Read(ref r)); }
    }
    public static void BanUser(string userId, long seconds, string reason)
    {
        var w = Wire.Args(); w.Text(userId); w.ULong((ulong)seconds); w.Text(reason); Wire.Tell(0x632cd6fd, w);
    }
    public static void BanAddress(string address, long seconds, string reason)
    {
        var w = Wire.Args(); w.Text(address); w.ULong((ulong)seconds); w.Text(reason); Wire.Tell(0xa27060b6, w);
    }
    public static void Unban(BanKind kind, string id)
    {
        var w = Wire.Args(); w.UInt((uint)kind); w.Text(id); Wire.Tell(0xb2c4bdfd, w);
    }
    /// <summary>Whether an account has a reserved slot.</summary>
    public static bool HasReservedSlot(string userId)
    {
        var w = Wire.Args(); w.Text(userId); var r = Wire.Ask(0x81a31a42, w); return r.Bool();
    }
    public static bool IsWhitelisted(string userId)
    {
        var w = Wire.Args(); w.Text(userId); var r = Wire.Ask(0xa4227665, w); return r.Bool();
    }
    /// <summary>Plays a 10 ms Opus frame (48 kHz, mono) on the speaker toys with this controller. Without a list of players everybody hears it.</summary>
    public static void SendAudio(int controller, byte[] frame, IReadOnlyList<Player>? players = null)
    {
        var w = Wire.Args(); w.Byte((byte)Math.Clamp(controller, 0, 0xff)); w.Bytes(frame); { if (players is { } v0) { w.Bool(true); w.UInt((uint)v0.Count); foreach (var v1 in v0) { w.UInt(v1.Id); } } else { w.Bool(false); } } Wire.Tell(0x727ec0b8, w);
    }
    /// <summary>Sends <c>PluginMessage</c> to every plugin.</summary>
    public static void Publish(string topic, byte[] data)
    {
        var w = Wire.Args(); w.Text(topic); w.Bytes(data); Wire.Tell(0xd22852a0, w);
    }
    internal static int NextSerial
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x768c867d, w); return (int)r.UInt(); }
    }
    internal static int NextNetId
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xd20bae68, w); return (int)r.UInt(); }
    }
    internal static void Log(int level, string text)
    {
        var w = Wire.Args(); w.Byte((byte)Math.Clamp(level, 0, 0xff)); w.Text(text); Wire.Tell(0xc60eca49, w);
    }
    internal static void SpawnDummy(int id, string name)
    {
        var w = Wire.Args(); w.UInt((uint)id); w.Text(name); Wire.Tell(0x12e7761a, w);
    }
    internal static List<Player> Select(string text)
    {
        var w = Wire.Args(); w.Text(text); var r = Wire.Ask(0xbf3e92e3, w); return r.List(static (ref Reader r) => new Player(r.UInt()));
    }
}

/// <summary>The round.</summary>
public static partial class Round
{
    public static bool IsStarted
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x1b71995e, w); return r.Bool(); }
    }
    public static bool IsEnded
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x431e35ab, w); return r.Bool(); }
    }
    /// <summary>Seconds since the start.</summary>
    public static double Duration
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x7e68a82c, w); return r.Double(); }
    }
    public static void Start()
    {
        var w = Wire.Args(); Wire.Tell(0xc8813b0e, w);
    }
    /// <summary>Restarts the round, for everybody to see.</summary>
    public static void Restart()
    {
        var w = Wire.Args(); Wire.Tell(0x735c4855, w);
    }
    /// <summary>Ends the round with the usual summary, whoever is left.</summary>
    public static void End()
    {
        var w = Wire.Args(); Wire.Tell(0xbe4b94db, w);
    }
    /// <summary>A locked round does not end.</summary>
    public static bool IsLocked
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x00818a19, w); return r.Bool(); }
        set { var w = Wire.Args(); w.Bool(value); Wire.Tell(0x7589633b, w); }
    }
    /// <summary>A locked lobby does not start the round.</summary>
    public static bool IsLobbyLocked
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xfcbb1e58, w); return r.Bool(); }
        set { var w = Wire.Args(); w.Bool(value); Wire.Tell(0x045f24e0, w); }
    }
    /// <summary>The seconds until the round starts, once there are enough players.</summary>
    public static int? LobbyTime
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x229f5b89, w); return (r.Bool() ? r.Int() : (int?)null); }
    }
    /// <summary>How many rounds this process has started.</summary>
    public static int Count
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xccd6304d, w); return r.Int(); }
    }
    /// <summary>Extra enemies the SCPs have to get rid of, shown in their counter.</summary>
    public static int ExtraTargets
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x62c2e6f1, w); return r.Int(); }
        set { var w = Wire.Args(); w.Int(value); Wire.Tell(0x123f68f0, w); }
    }
    public static RoundStats Stats
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x61cdae8a, w); return RoundStats.Read(ref r); }
    }
}

/// <summary>The facility and what lies in it.</summary>
public static partial class Map
{
    public static int Seed
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xfd6284af, w); return r.Int(); }
    }
    public static List<Room> Rooms
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xf53b6041, w); return r.List(static (ref Reader r) => new Room(r.UInt())); }
    }
    public static List<Door> Doors
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x261e0f27, w); return r.List(static (ref Reader r) => new Door(r.UInt())); }
    }
    /// <summary>The door with a name like <c>GATE_B</c>.</summary>
    public static Door? GetDoor(string name)
    {
        var w = Wire.Args(); w.Text(name); var r = Wire.Ask(0xd67e5b1e, w); return (r.Bool() ? new Door(r.UInt()) : (Door?)null);
    }
    public static List<Elevator> Elevators
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x545cade7, w); return r.List(static (ref Reader r) => new Elevator(r.UInt())); }
    }
    public static List<Generator> Generators
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x5484233f, w); return r.List(static (ref Reader r) => new Generator(r.UInt())); }
    }
    public static List<Tesla> Teslas
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x7c6b762b, w); return r.List(static (ref Reader r) => new Tesla(r.UInt())); }
    }
    public static List<Locker> Lockers
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xb7c04753, w); return r.List(static (ref Reader r) => new Locker(r.UInt())); }
    }
    public static List<Window> Windows
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xd3c8da5b, w); return r.List(static (ref Reader r) => new Window(r.UInt())); }
    }
    public static List<Camera> Cameras
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x5e951095, w); return r.List(static (ref Reader r) => new Camera(r.UInt())); }
    }
    public static List<Pickup> Pickups
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xb7d2d923, w); return r.List(static (ref Reader r) => new Pickup(r.UInt())); }
    }
    public static List<Ragdoll> Ragdolls
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x8c29c843, w); return r.List(static (ref Reader r) => new Ragdoll(r.UInt())); }
    }
    public static List<Toy> Toys
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x155679e7, w); return r.List(static (ref Reader r) => new Toy(r.UInt())); }
    }
    public static List<Hazard> Hazards
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xa7ae124b, w); return r.List(static (ref Reader r) => new Hazard(r.UInt())); }
    }
    public static Room? GetRoomAt(Vector3 position)
    {
        var w = Wire.Args(); w.Vector3(position); var r = Wire.Ask(0xb8a1c060, w); return (r.Bool() ? new Room(r.UInt()) : (Room?)null);
    }
    /// <summary>The first wall, door or glass on the way.</summary>
    public static RayHit? Raycast(Vector3 from, Vector3 direction, float distance)
    {
        var w = Wire.Args(); w.Vector3(from); w.Vector3(direction); w.Float(distance); var r = Wire.Ask(0x4b0a9b5e, w); return (r.Bool() ? RayHit.Read(ref r) : (RayHit?)null);
    }
    /// <summary>The first thing a bullet or a hand would touch on the way, and where. The ray goes through <c>ignore</c>, which is usually the player whose eyes it starts from.</summary>
    public static (Target, RayHit)? GetTarget(Vector3 from, Vector3 direction, float distance, Player? ignore = null)
    {
        var w = Wire.Args(); w.Vector3(from); w.Vector3(direction); w.Float(distance); { if (ignore is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } } var r = Wire.Ask(0x3baf424e, w); return (r.Bool() ? (Target.Read(ref r), RayHit.Read(ref r)) : ((Target, RayHit)?)null);
    }
    /// <summary>A spot where a role spawns.</summary>
    public static (Vector3, float)? GetSpawnPoint(RoleTypeId role)
    {
        var w = Wire.Args(); w.UInt((uint)((int)role + 1)); var r = Wire.Ask(0x30777bd3, w); return (r.Bool() ? (r.Vector3(), r.Float()) : ((Vector3, float)?)null);
    }
    /// <summary>Turns off the lights of a zone, or of the whole facility.</summary>
    public static void BlackOut(FacilityZone? zone, float seconds)
    {
        var w = Wire.Args(); { if (zone is { } v0) { w.Bool(true); w.UInt((uint)v0); } else { w.Bool(false); } } w.Float(seconds); Wire.Tell(0xe5b613bb, w);
    }
    /// <summary>Colours all lights, or gives them back their own colour.</summary>
    public static void SetLightColor(Color? color)
    {
        var w = Wire.Args(); { if (color is { } v0) { w.Bool(true); w.Color(v0); } else { w.Bool(false); } } Wire.Tell(0x91b1e39b, w);
    }
    /// <summary>Makes something blow up, in the name of a player or of nobody.</summary>
    public static void Explode(Vector3 position, ExplosionKind kind, Player? owner = null)
    {
        var w = Wire.Args(); w.Vector3(position); w.UInt((uint)kind); { if (owner is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } } Wire.Tell(0x3056ff87, w);
    }
    /// <summary>Leaves a tantrum of SCP-173.</summary>
    public static void SpawnTantrum(Vector3 position)
    {
        var w = Wire.Args(); w.Vector3(position); Wire.Tell(0x6c0e0ad0, w);
    }
    internal static void SpawnPickup(int id, int serial, ItemType kind, Vector3 position, Quaternion rotation)
    {
        var w = Wire.Args(); w.UInt((uint)id); w.UInt((uint)Math.Clamp(serial, 0, 0xffff)); w.UInt((uint)((int)kind + 1)); w.Vector3(position); w.Quaternion(rotation); Wire.Tell(0xa26bc4b7, w);
    }
    internal static void SpawnProjectile(int id, int serial, ItemType kind, Vector3 position, Vector3 velocity, Player? owner, float? fuse)
    {
        var w = Wire.Args(); w.UInt((uint)id); w.UInt((uint)Math.Clamp(serial, 0, 0xffff)); w.UInt((uint)((int)kind + 1)); w.Vector3(position); w.Vector3(velocity); { if (owner is { } v0) { w.Bool(true); w.UInt(v0.Id); } else { w.Bool(false); } } { if (fuse is { } v0) { w.Bool(true); w.Float(v0); } else { w.Bool(false); } } Wire.Tell(0x2ecfc0bc, w);
    }
    internal static void SpawnRagdoll(int id, RoleTypeId role, string nickname, Vector3 position, Quaternion rotation, string reason)
    {
        var w = Wire.Args(); w.UInt((uint)id); w.UInt((uint)((int)role + 1)); w.Text(nickname); w.Vector3(position); w.Quaternion(rotation); w.Text(reason); Wire.Tell(0xe14f55b8, w);
    }
    internal static void SpawnToy(int id, ToyKind kind, Vector3 position, Quaternion rotation, Vector3 scale)
    {
        var w = Wire.Args(); w.UInt((uint)id); kind.Write(w); w.Vector3(position); w.Quaternion(rotation); w.Vector3(scale); Wire.Tell(0x4b3493a7, w);
    }
}

/// <summary>The alpha warhead.</summary>
public static partial class Warhead
{
    /// <summary>Whether the countdown is running.</summary>
    public static bool IsStarted
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xedca8f96, w); return r.Bool(); }
    }
    public static bool IsDetonated
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x3ae2df4b, w); return r.Bool(); }
    }
    /// <summary>The seconds until the detonation, while the countdown is running.</summary>
    public static float? TimeLeft
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x8f9e7103, w); return (r.Bool() ? r.Float() : (float?)null); }
    }
    public static void SetTimeLeft(float seconds)
    {
        var w = Wire.Args(); w.Float(seconds); Wire.Tell(0xfcd9a88d, w);
    }
    public static void Start()
    {
        var w = Wire.Args(); Wire.Tell(0xefb09e26, w);
    }
    public static void Stop()
    {
        var w = Wire.Args(); Wire.Tell(0xccb68e20, w);
    }
    public static void Detonate()
    {
        var w = Wire.Args(); Wire.Tell(0x5da4a7fc, w);
    }
    /// <summary>A locked warhead cannot be stopped.</summary>
    public static bool IsLocked
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x17cde451, w); return r.Bool(); }
        set { var w = Wire.Args(); w.Bool(value); Wire.Tell(0x4cb198b3, w); }
    }
    /// <summary>The lever in the warhead room.</summary>
    public static bool Lever
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x3106a53e, w); return r.Bool(); }
        set { var w = Wire.Args(); w.Bool(value); Wire.Tell(0x5ce2cf19, w); }
    }
    /// <summary>Whether the button on the surface was unlocked with a card.</summary>
    public static bool IsUnlocked
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x5200f846, w); return r.Bool(); }
        set { var w = Wire.Args(); w.Bool(value); Wire.Tell(0xeebf78f6, w); }
    }
    /// <summary>The seconds until the countdown can start again, after it was stopped.</summary>
    public static float Cooldown
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xbfe6da98, w); return r.Float(); }
    }
    public static void Shake()
    {
        var w = Wire.Args(); Wire.Tell(0xfec61b24, w);
    }
}

/// <summary>The decontamination of the light containment zone.</summary>
public static partial class Decontamination
{
    public static DecontaminationState State
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x0ef8911e, w); return (DecontaminationState)r.UInt(); }
    }
    /// <summary>Seconds of the timer.</summary>
    public static double Elapsed
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xceb3ddf5, w); return r.Double(); }
    }
    public static void SetEnabled(bool enabled)
    {
        var w = Wire.Args(); w.Bool(enabled); Wire.Tell(0xd96116a5, w);
    }
    /// <summary>Skips the countdown.</summary>
    public static void Begin()
    {
        var w = Wire.Args(); Wire.Tell(0x09bb798a, w);
    }
}

/// <summary>C.A.S.S.I.E., the voice of the facility.</summary>
public static partial class Cassie
{
    public static bool IsSpeaking
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x802cbcaf, w); return r.Bool(); }
    }
    /// <summary>Whether the voice knows a word.</summary>
    public static bool Knows(string word)
    {
        var w = Wire.Args(); w.Text(word); var r = Wire.Ask(0x6260cea3, w); return r.Bool();
    }
    /// <summary>The seconds a message takes.</summary>
    public static float GetDuration(string text)
    {
        var w = Wire.Args(); w.Text(text); var r = Wire.Ask(0xbee005c0, w); return r.Float();
    }
    /// <summary>Says words the voice knows. <c>subtitles</c> replaces the text on the screens; an empty one shows none. <c>chime</c> starts with the usual sound.</summary>
    public static void Say(string text, string? subtitles = null, bool chime = true)
    {
        var w = Wire.Args(); w.Text(text); { if (subtitles is { } v0) { w.Bool(true); w.Text(v0); } else { w.Bool(false); } } w.Bool(chime); Wire.Tell(0x3937cf0e, w);
    }
    public static void Clear()
    {
        var w = Wire.Args(); Wire.Tell(0x1a98cdbd, w);
    }
}

/// <summary>The waves that bring players back.</summary>
public static partial class Respawn
{
    /// <summary>The seconds until a wave may spawn.</summary>
    public static float GetTimeLeft(WaveKind wave)
    {
        var w = Wire.Args(); w.UInt((uint)wave); var r = Wire.Ask(0xac29b931, w); return r.Float();
    }
    public static void SetTimeLeft(WaveKind wave, float seconds)
    {
        var w = Wire.Args(); w.UInt((uint)wave); w.Float(seconds); Wire.Tell(0x279e64b4, w);
    }
    public static int GetTokens(WaveKind wave)
    {
        var w = Wire.Args(); w.UInt((uint)wave); var r = Wire.Ask(0x73bd37fb, w); return r.Int();
    }
    public static void SetTokens(WaveKind wave, int tokens)
    {
        var w = Wire.Args(); w.UInt((uint)wave); w.Int(tokens); Wire.Tell(0xdbd6ac0a, w);
    }
    public static float GetInfluence(Faction faction)
    {
        var w = Wire.Args(); w.UInt((uint)faction); var r = Wire.Ask(0x14d6437c, w); return r.Float();
    }
    public static void SetInfluence(Faction faction, float influence)
    {
        var w = Wire.Args(); w.UInt((uint)faction); w.Float(influence); Wire.Tell(0x3b7e3089, w);
    }
    /// <summary>Spawns a wave now, without the vehicle.</summary>
    public static void Spawn(WaveKind wave)
    {
        var w = Wire.Args(); w.UInt((uint)wave); Wire.Tell(0x5ea7ce96, w);
    }
    /// <summary>Sends the helicopter or the car, and then the wave.</summary>
    public static void Arrive(WaveKind wave)
    {
        var w = Wire.Args(); w.UInt((uint)wave); Wire.Tell(0xdd98de54, w);
    }
}

/// <summary>SCP-914.</summary>
public static partial class Scp914
{
    public static KnobSetting Knob
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x9a926996, w); return (KnobSetting)r.UInt(); }
        set { var w = Wire.Args(); w.UInt((uint)value); Wire.Tell(0x7916b5a7, w); }
    }
    public static bool IsRunning
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xf055d67e, w); return r.Bool(); }
    }
    public static void Activate()
    {
        var w = Wire.Args(); Wire.Tell(0x3cf213d3, w);
    }
    public static Vector3? Position
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x8e15d767, w); return (r.Bool() ? r.Vector3() : (Vector3?)null); }
    }
}

/// <summary>SCP-079. For players with another role everything is 0 and changes do nothing.</summary>
public static partial class Scp079
{
    public static int GetExperience(Player player)
    {
        var w = Wire.Args(); w.UInt(player.Id); var r = Wire.Ask(0xeaaef827, w); return (int)r.UInt();
    }
    public static void SetExperience(Player player, int experience)
    {
        var w = Wire.Args(); w.UInt(player.Id); w.UInt((uint)experience); Wire.Tell(0x9c652f7a, w);
    }
    /// <summary>From 1 to 5.</summary>
    public static int GetLevel(Player player)
    {
        var w = Wire.Args(); w.UInt(player.Id); var r = Wire.Ask(0x8afbd32f, w); return (int)r.UInt();
    }
    public static void SetLevel(Player player, int level)
    {
        var w = Wire.Args(); w.UInt(player.Id); w.UInt((uint)level); Wire.Tell(0x5436dcd0, w);
    }
    /// <summary>The power for its abilities.</summary>
    public static float GetEnergy(Player player)
    {
        var w = Wire.Args(); w.UInt(player.Id); var r = Wire.Ask(0xb44e0caa, w); return r.Float();
    }
    public static void SetEnergy(Player player, float energy)
    {
        var w = Wire.Args(); w.UInt(player.Id); w.Float(energy); Wire.Tell(0x652665c3, w);
    }
    public static float GetMaxEnergy(Player player)
    {
        var w = Wire.Args(); w.UInt(player.Id); var r = Wire.Ask(0x6b986d2d, w); return r.Float();
    }
    public static Camera? GetCamera(Player player)
    {
        var w = Wire.Args(); w.UInt(player.Id); var r = Wire.Ask(0xc11cfc80, w); return (r.Bool() ? new Camera(r.UInt()) : (Camera?)null);
    }
    public static void SetCamera(Player player, Camera camera)
    {
        var w = Wire.Args(); w.UInt(player.Id); w.UInt(camera.Id); Wire.Tell(0x6dccb3ce, w);
    }
    /// <summary>Cuts the signal for a while. 0 gives it back.</summary>
    public static void CutSignal(Player player, float seconds)
    {
        var w = Wire.Args(); w.UInt(player.Id); w.Float(seconds); Wire.Tell(0x369b2a13, w);
    }
    public static bool HasSignal(Player player)
    {
        var w = Wire.Args(); w.UInt(player.Id); var r = Wire.Ask(0x2b3411d4, w); return r.Bool();
    }
}

/// <summary>The intercom of the entrance zone.</summary>
public static partial class Intercom
{
    public static IntercomState State
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xf92e2d3c, w); return (IntercomState)r.UInt(); }
    }
    public static Player? Speaker
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0xbbd162d4, w); return (r.Bool() ? new Player(r.UInt()) : (Player?)null); }
    }
    /// <summary>The seconds left of the speech or the cooldown.</summary>
    public static float TimeLeft
    {
        get { var w = Wire.Args(); var r = Wire.Ask(0x48736759, w); return r.Float(); }
    }
    /// <summary>Replaces the text of the display.</summary>
    public static void SetText(string? text)
    {
        var w = Wire.Args(); { if (text is { } v0) { w.Bool(true); w.Text(v0); } else { w.Bool(false); } } Wire.Tell(0xcf56ffc7, w);
    }
    /// <summary>Ends the speech or the cooldown.</summary>
    public static void Reset()
    {
        var w = Wire.Args(); Wire.Tell(0x148c0b76, w);
    }
}

/// <summary>The menu of server-specific settings in the options of the game.</summary>
public static partial class Settings
{
    /// <summary>Replaces the settings of this server, for everybody. The answers arrive as <c>PlayerChangedSetting</c>.</summary>
    public static void Define(IReadOnlyList<Setting> entries)
    {
        var w = Wire.Args(); w.UInt((uint)entries.Count); foreach (var v0 in entries) { v0.Write(w); } Wire.Tell(0xd34bb046, w);
    }
}
