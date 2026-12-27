using System.ComponentModel;

namespace Patina.Hosting;

/// <summary>Makes a call to the server. The answer is good until the next one.</summary>
internal delegate ReadOnlySpan<byte> ServerCall(uint id, ReadOnlySpan<byte> args);

/// <summary>What <c>plugins</c> shows about a plugin.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public sealed record PluginInfo(string Name, string Version, string Authors, string Description);

/// <summary>Runs the plugin for the server. Only the code the compiler writes for a plugin needs this.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public sealed class PluginHost
{
    // The operations of crates/sl-plugin/src/abi.rs.
    private const uint Info = 0, Enable = 1, OnEvent = 2, OnCommand = 3, OnTick = 4, Disable = 5;

    private readonly PluginInfo info;
    private readonly Func<Plugin> create;
    private readonly Continuations continuations = new();
    private Plugin? plugin;

    private PluginHost(PluginInfo info, Func<Plugin> create) => (this.info, this.create) = (info, create);
    public static PluginHost Create(PluginInfo info, Func<Plugin> create) => new(info, create);
    public static PluginHost Create<T>(PluginInfo info, Func<Plugin<T>> create, Converter<T> config) where T : class, new() =>
        new(info, () =>
        {
            var plugin = create();
            plugin.Config = ConfigFile.Load(config, plugin.Config);
            return plugin;
        });

    internal void Run(uint op, uint index, ReadOnlySpan<byte> data, Writer answer)
    {
        SynchronizationContext.SetSynchronizationContext(continuations);
        var r = new Reader(data);
        switch (op)
        {
            case Info:
                answer.Text(info.Name);
                answer.Text(info.Version);
                answer.Text(info.Authors);
                answer.Text(info.Description);
                return;
            case Enable:
                Start(ref r, answer);
                break;
            case OnEvent:
                Events.Handlers[(int)index]?.Run(data, answer);
                break;
            case OnCommand:
                var player = r.Bool() ? new Player(r.UInt()) : null;
                var call = new CommandCall(player, (CommandOrigin)r.UInt(), r.Text(), r.List(static (ref Reader r) => r.Text()));
                try
                {
                    var text = Commands.All[(int)index].Run(call);
                    answer.UInt(0);
                    answer.Text(text ?? "");
                }
                catch (CommandException e)
                {
                    answer.Clear().UInt(1);
                    answer.Text(e.Message);
                }
                break;
            case OnTick:
                Timers.Tick(r.Double(), r.UInt());
                Http.Tick();
                break;
            case Disable:
                plugin?.OnDisable();
                break;
            default:
                throw new NotSupportedException($"unknown operation {op}");
        }
        continuations.Run();
    }

    private void Start(ref Reader r, Writer answer)
    {
        var (config, data) = (r.Text(), r.Text());
        (Timers.Now, Timers.Round) = (r.Double(), r.UInt());
        var log = new LogWriter();
        Console.SetOut(log);
        Console.SetError(log);
        try
        {
            plugin = create();
            (plugin.ConfigFolder, plugin.DataFolder) = (config, data);
            plugin.OnEnable();
        }
        catch (ConfigException e)
        {
            answer.UInt(1);
            answer.Text(e.Message);
            return;
        }
        // From here on the server knows handlers by their place.
        Events.Handlers.RemoveAll(static h => h is null);
        Events.Closed = true;
        answer.UInt(0);
        answer.UInt((uint)Events.Handlers.Count);
        foreach (var handler in Events.Handlers)
        {
            answer.UInt(handler!.Event);
            answer.Byte((byte)handler.Priority);
        }
        answer.UInt((uint)Commands.All.Count);
        foreach (var (command, _) in Commands.All)
        {
            answer.Text(command.Name);
            answer.UInt((uint)command.Aliases.Count);
            foreach (var alias in command.Aliases) answer.Text(alias);
            answer.Text(command.Description);
            answer.Text(command.Usage);
            answer.Bool(command.Permission is not null);
            if (command.Permission is { } permission) answer.Text(permission);
            answer.Bool(command.ForAdmins);
            answer.Bool(command.ForPlayers);
        }
    }
}
