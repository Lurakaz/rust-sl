// Compares the bytes of every event and call with the ones Rust writes:
// cargo run -p sl-csharp -- samples samples.bin && dotnet run --project sdk/csharp/Tests samples.bin
using System.Buffers.Binary;
using Patina;

static class Program
{
    /// <summary>Reads an event and writes it again.</summary>
    public static void Copy<T>(ref Reader r, Writer w) where T : Event, IEvent<T> => T.Read(ref r).Write(w);

    static int Main(string[] args)
    {
        var data = File.ReadAllBytes(args[0]);
        var at = 0;
        ReadOnlySpan<byte> Take(int count) => data.AsSpan((at += count) - count, count);
        uint Number() => BinaryPrimitives.ReadUInt32LittleEndian(Take(4));

        int events = 0, calls = 0, wrong = 0;
        var kinds = new HashSet<uint>();
        while (at < data.Length)
        {
            var isCall = Take(1)[0] == 1;
            var id = Number();
            var expected = Take((int)Number()).ToArray();
            var reader = new Reader(expected);
            var writer = new Writer();
            kinds.Add(id);
            string? problem;
            if (isCall)
            {
                calls++;
                var answer = Take((int)Number()).ToArray();
                (uint Id, byte[] Args)? made = null;
                Wire.Server = (called, bytes) =>
                {
                    if (made is not null) throw new InvalidOperationException("called twice");
                    made = (called, bytes.ToArray());
                    return answer;
                };
                var known = Generated.Call(id, ref reader, writer);
                problem = !known ? "not known"
                    : made is not { } call ? "did not call the server"
                    : call.Id != id ? $"called {call.Id:x8}"
                    : !call.Args.AsSpan().SequenceEqual(expected) ? $"arguments\n  {Hex(expected)}\n  {Hex(call.Args)}"
                    : !writer.Written.SequenceEqual(answer) ? $"answer\n  {Hex(answer)}\n  {Hex(writer.Written)}"
                    : null;
            }
            else
            {
                events++;
                problem = !Generated.Event(id, ref reader, writer) ? "not known"
                    : !writer.Written.SequenceEqual(expected) ? $"bytes\n  {Hex(expected)}\n  {Hex(writer.Written)}"
                    : null;
            }
            if (problem is null) continue;
            if (++wrong <= 20) Console.WriteLine($"{(isCall ? "call" : "event")} {id:x8}: {problem}");
        }
        Console.WriteLine($"{events} events and {calls} calls of {kinds.Count} kinds, {wrong} wrong");
        if (wrong > 0 || kinds.Count == 0) return 1;

        var console = Console.Out;
        PluginTests.All();
        console.WriteLine("the plugin works");
        return 0;
    }
    static string Hex(ReadOnlySpan<byte> bytes) => Convert.ToHexString(bytes);
}
