using System.Text;

namespace Patina;

/// <summary>Lines for the console and the log of the server, with the name of the plugin before them.</summary>
public static class Log
{
    public static void Error(object? text) => Server.Log(1, $"{text}");
    public static void Warn(object? text) => Server.Log(2, $"{text}");
    public static void Info(object? text) => Server.Log(3, $"{text}");
    /// <summary>Only shows when the server runs with <c>RUST_LOG=debug</c>.</summary>
    public static void Debug(object? text) => Server.Log(4, $"{text}");
}

/// <summary>Sends what a plugin writes with <c>Console.WriteLine</c> to the log.</summary>
internal sealed class LogWriter : TextWriter
{
    private readonly StringBuilder line = new();
    public override Encoding Encoding => Encoding.UTF8;
    public override void Write(char value)
    {
        if (value == '\n') { Log.Info(line.ToString().TrimEnd('\r')); line.Clear(); }
        else line.Append(value);
    }
}
