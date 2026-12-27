// The bytes the server and its plugins exchange: the postcard format of Rust.
using System.Buffers.Binary;
using System.Numerics;
using System.Text;
using Patina.Hosting;

namespace Patina;

/// <summary>Reads what the server wrote. The end reads as zeros, like the server's own plugins do it.</summary>
internal ref struct Reader(ReadOnlySpan<byte> data)
{
    public delegate T Item<T>(ref Reader r);
    private ReadOnlySpan<byte> rest = data;

    private ReadOnlySpan<byte> Take(int count)
    {
        count = Math.Clamp(count, 0, rest.Length);
        var taken = rest[..count];
        rest = rest[count..];
        return taken;
    }
    public byte Byte() => Take(1) is [var value] ? value : (byte)0;
    public bool Bool() => Byte() != 0;
    public ulong ULong()
    {
        ulong value = 0;
        for (var shift = 0; shift < 64; shift += 7)
        {
            var part = Byte();
            value |= (ulong)(part & 0x7f) << shift;
            if (part < 0x80) break;
        }
        return value;
    }
    public uint UInt() => (uint)ULong();
    public long Long() { var v = ULong(); return (long)(v >> 1) ^ -(long)(v & 1); }
    public int Int() => (int)Long();
    public float Float() => BinaryPrimitives.TryReadSingleLittleEndian(Take(4), out var v) ? v : 0;
    public double Double() => BinaryPrimitives.TryReadDoubleLittleEndian(Take(8), out var v) ? v : 0;
    public string Text() => Encoding.UTF8.GetString(Take((int)UInt()));
    public byte[] Bytes() => Take((int)UInt()).ToArray();
    public List<T> List<T>(Item<T> read)
    {
        var count = Math.Min((int)UInt(), rest.Length);
        var list = new List<T>(count);
        for (var i = 0; i < count; i++) list.Add(read(ref this));
        return list;
    }
    public Vector2 Vector2() => new(Float(), Float());
    public Vector3 Vector3() => new(Float(), Float(), Float());
    public Quaternion Quaternion() => new(Float(), Float(), Float(), Float());
    public Look Look() => new(Float(), Float());
    public Color Color() => new(Float(), Float(), Float(), Float());
}

internal sealed class Writer
{
    // Pinned, so that the server can read it.
    private byte[] data = GC.AllocateUninitializedArray<byte>(256, true);
    private int length;

    public byte[] Array => data;
    public ReadOnlySpan<byte> Written => data.AsSpan(0, length);
    public Writer Clear() { length = 0; return this; }
    private Span<byte> Next(int count)
    {
        if (length + count > data.Length)
        {
            var bigger = GC.AllocateUninitializedArray<byte>(Math.Max(data.Length * 2, length + count), true);
            Written.CopyTo(bigger);
            data = bigger;
        }
        length += count;
        return data.AsSpan(length - count, count);
    }
    public void Byte(byte v) => Next(1)[0] = v;
    public void Bool(bool v) => Byte(v ? (byte)1 : (byte)0);
    public void ULong(ulong v)
    {
        for (; v >= 0x80; v >>= 7) Byte((byte)(v | 0x80));
        Byte((byte)v);
    }
    public void UInt(uint v) => ULong(v);
    public void Long(long v) => ULong((ulong)((v << 1) ^ (v >> 63)));
    public void Int(int v) => Long(v);
    public void Float(float v) => BinaryPrimitives.WriteSingleLittleEndian(Next(4), v);
    public void Double(double v) => BinaryPrimitives.WriteDoubleLittleEndian(Next(8), v);
    public void Text(string v)
    {
        UInt((uint)Encoding.UTF8.GetByteCount(v));
        Raw(v);
    }
    /// <summary>A text without its length.</summary>
    public void Raw(string v) => Encoding.UTF8.GetBytes(v, Next(Encoding.UTF8.GetByteCount(v)));
    public void Bytes(byte[] v) { UInt((uint)v.Length); v.CopyTo(Next(v.Length)); }
    public void Vector2(Vector2 v) { Float(v.X); Float(v.Y); }
    public void Vector3(Vector3 v) { Float(v.X); Float(v.Y); Float(v.Z); }
    public void Quaternion(Quaternion v) { Float(v.X); Float(v.Y); Float(v.Z); Float(v.W); }
    public void Look(Look v) { Float(v.Yaw); Float(v.Pitch); }
    public void Color(Color v) { Float(v.R); Float(v.G); Float(v.B); Float(v.A); }
}

/// <summary>The way to the server.</summary>
internal static class Wire
{
    private static readonly Writer args = new();
    public static ServerCall? Server;

    public static Writer Args() => args.Clear();
    /// <summary>The server logs calls it does not know. Their answer reads as zeros.</summary>
    public static Reader Ask(uint id, Writer args) => new(Send(id, args));
    public static void Tell(uint id, Writer args) => Send(id, args);
    private static ReadOnlySpan<byte> Send(uint id, Writer args)
    {
        if (Server is null) throw new InvalidOperationException("There is no server yet: use OnEnable instead of the constructor.");
        return Server(id, args.Written);
    }
}
