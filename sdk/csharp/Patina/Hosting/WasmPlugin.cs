using System.ComponentModel;
using System.Runtime.InteropServices;

namespace Patina.Hosting;

/// <summary>The two functions of <c>plugin.wit</c>, as WebAssembly components pass bytes around.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static unsafe class WasmPlugin
{
    [DllImport("$root", EntryPoint = "request"), WasmImportLinkage]
    private static extern void Request(uint id, byte* args, int size, Answer* answer);

    /// <summary>An <c>option</c> or <c>result</c> with bytes in it.</summary>
    private struct Answer
    {
        public byte Kind;
        public byte* Data;
        public int Size;
    }
    // One for each way, at a place that does not move.
    private static readonly Answer* incoming = (Answer*)NativeMemory.AllocZeroed((nuint)sizeof(Answer));
    private static readonly Answer* outgoing = (Answer*)NativeMemory.AllocZeroed((nuint)sizeof(Answer));
    private static readonly Writer writer = new();

    /// <summary>The <c>run</c> function of a plugin. The answer is good until the next call.</summary>
    public static nint Run(PluginHost host, int op, int index, nint data, int size)
    {
        Wire.Server ??= Ask;
        outgoing->Kind = 0;
        try
        {
            host.Run((uint)op, (uint)index, new((void*)data, size), writer.Clear());
        }
        catch (Exception e)
        {
            // The server logs it, and the plugin goes on.
            outgoing->Kind = 1;
            writer.Clear().Raw(e.ToString());
        }
        if (size > 0) NativeMemory.Free((void*)data);
        // The array of the writer is pinned.
        outgoing->Data = (byte*)Marshal.UnsafeAddrOfPinnedArrayElement(writer.Array, 0);
        outgoing->Size = writer.Written.Length;
        return (nint)outgoing;
    }

    private static ReadOnlySpan<byte> Ask(uint id, ReadOnlySpan<byte> args)
    {
        if (incoming->Kind != 0 && incoming->Size > 0) NativeMemory.Free(incoming->Data);
        incoming->Kind = 0;
        fixed (byte* start = args) Request(id, start, args.Length, incoming);
        return incoming->Kind == 0 ? default : new(incoming->Data, incoming->Size);
    }
}
