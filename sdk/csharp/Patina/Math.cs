using System.Globalization;
using System.Numerics;

namespace Patina;

/// <summary>Where a player looks, in degrees.</summary>
/// <param name="Yaw">The turn around the vertical axis, from 0 to 360.</param>
/// <param name="Pitch">-88 looks straight up and 88 straight down.</param>
public readonly record struct Look(float Yaw, float Pitch)
{
    /// <summary>The look from one point at another.</summary>
    public static Look At(Vector3 from, Vector3 to)
    {
        var d = to - from;
        var yaw = float.RadiansToDegrees(MathF.Atan2(d.X, d.Z));
        return new(yaw < 0 ? yaw + 360 : yaw, -float.RadiansToDegrees(MathF.Atan2(d.Y, float.Hypot(d.X, d.Z))));
    }
    public Vector3 Direction
    {
        get
        {
            var (sy, cy) = MathF.SinCos(float.DegreesToRadians(Yaw));
            var (sp, cp) = MathF.SinCos(float.DegreesToRadians(Pitch));
            return new(sy * cp, -sp, cy * cp);
        }
    }
}

/// <summary>Red, green, blue and opacity. 1 is full; lights and toys can go beyond it.</summary>
public readonly record struct Color(float R, float G, float B, float A = 1)
{
    public static readonly Color White = new(1, 1, 1), Black = new(0, 0, 0), Red = new(1, 0, 0), Green = new(0, 1, 0);
    public static readonly Color Blue = new(0, 0, 1), Yellow = new(1, 0.92f, 0.016f);

    /// <summary>Reads <c>#rrggbb</c> or <c>#rrggbbaa</c>, with or without the <c>#</c>.</summary>
    public static bool TryParse(string text, out Color color)
    {
        color = default;
        text = text.TrimStart('#');
        if (text.Length is not (6 or 8) || !uint.TryParse(text, NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out var v))
            return false;
        if (text.Length == 6) v = v << 8 | 0xff;
        color = new((v >> 24) / 255f, (v >> 16 & 0xff) / 255f, (v >> 8 & 0xff) / 255f, (v & 0xff) / 255f);
        return true;
    }
    public static Color Parse(string text) =>
        TryParse(text, out var color) ? color : throw new FormatException($"\"{text}\" is no colour like #ff8800");
    /// <summary>The colour as <c>#rrggbbaa</c>, or <c>#rrggbb</c> if nothing shines through.</summary>
    public string ToHex()
    {
        static int Part(float v) => (int)MathF.Round(Math.Clamp(v, 0, 1) * 255);
        return $"#{Part(R):x2}{Part(G):x2}{Part(B):x2}" + (Part(A) == 255 ? "" : $"{Part(A):x2}");
    }
}

/// <summary>Rotations in degrees, like Unity counts them.</summary>
public static class Rotation
{
    /// <summary>Unity's <c>Quaternion.Euler</c>: degrees around Z, then X, then Y.</summary>
    public static Quaternion FromEuler(float x, float y, float z) => Quaternion.CreateFromYawPitchRoll(
        float.DegreesToRadians(y), float.DegreesToRadians(x), float.DegreesToRadians(z));
    /// <summary>A turn around the vertical axis, like the yaw of a player.</summary>
    public static Quaternion FromYaw(float degrees) => FromEuler(0, degrees, 0);
    /// <summary>Turns a direction.</summary>
    public static Vector3 Rotate(this Quaternion rotation, Vector3 direction) => Vector3.Transform(direction, rotation);
    /// <summary>Where something with this rotation points at.</summary>
    public static Vector3 Forward(this Quaternion rotation) => rotation.Rotate(Vector3.UnitZ);
}
