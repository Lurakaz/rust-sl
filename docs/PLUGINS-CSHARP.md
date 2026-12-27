# Plugins in C#

> [!NOTE]
> This is experimental: names can still change. Plugins in Rust stay as they are.
>
> In 1.5.0 the package was called `RustSL.Plugin`. To update such a plugin, change the first line of
> its `.csproj` to `<Project Sdk="Patina/1.6.0">`. Plugins compiled for 1.5.0 still load.

A plugin in C# uses Patina, the plugin API of rust-sl. It is compiled to WebAssembly, and the
server compiles that to machine code when it loads it. So one `.wasm` file runs on Windows and
Linux, the server needs no .NET, and a plugin that crashes or hangs is stopped without taking the
server with it.

It is not a way to load LabAPI or EXILED plugins. They use Unity and the code of the official
server, which are not there. The API is another one, but [a similar one](#coming-from-exiled-or-labapi).

[PLUGINS.md](PLUGINS.md) tells where plugins, settings and permissions are.

## A first plugin

You need the [.NET 10 SDK](https://dotnet.microsoft.com/download) on Windows or Linux, x64.
On Windows the compiler also needs the
[Visual C++ Redistributable](https://aka.ms/vc14/vc_redist.x64.exe), which most computers have.
Download `csharp-plugin.zip` from the [latest release](https://github.com/rustsl-labs/rust-sl/releases/latest)
and unpack it. It is a small plugin that works already:

```xml
<!-- MyPlugin.csproj -->
<Project Sdk="Patina/1.6.0">
  <PropertyGroup>
    <Version>1.0.0</Version>
    <Authors>You</Authors>
    <Description>Says hello</Description>
  </PropertyGroup>
</Project>
```

```csharp
public class Config
{
    [Description("Everybody who joins sees it.")]
    public string Greeting { get; set; } = "Welcome, {name}!";
}

public class MyPlugin : Plugin<Config>
{
    private int joined;

    public override void OnEnable()
    {
        Events.PlayerJoined += e =>
        {
            joined++;
            e.Player.Broadcast(Config.Greeting.Replace("{name}", e.Player.Name), 10);
        };
        Events.PlayerHurting += e =>
        {
            if (e.Player.Role == RoleTypeId.Tutorial) e.Cancel();
        };
        Commands.Add("joined", "Counts the players who came", _ => $"{joined} players joined");
    }
}
```

`dotnet build` leaves `bin/MyPlugin.wasm`. Copy it to `plugins/global` or `plugins/<port>` and
start the server, or use `plugins reload`. The first build downloads the compiler, about 600 MB on
Windows and 200 MB on Linux. After that a build takes some seconds.

Patina is also on [nuget.org](https://www.nuget.org/packages/Patina). To start without the zip, make
the two files yourself, and to update a plugin, change the version in the first line of its
`.csproj`.

[`sdk/csharp/Example`](../sdk/csharp/Example/Example.cs) is a longer one, with a command, a timer, a
menu and kill streaks. An editor like Visual Studio, Rider or VS Code shows what every event and
function does.

## Settings

`Plugin<Config>` reads `config.toml` into `Config` before `OnEnable`. The public properties become
its keys, so `TipSeconds` is `tip_seconds`, and the file starts with the values of a new object. A
`[Description]` goes above the key as a comment.

Settings can be `bool`, numbers, `string`, enums, `Vector2`, `Vector3`, `Color`, `List`, `HashSet`,
`Dictionary`, arrays, and your own classes with such properties. The compiler tells about others.
Keys that are missing in the file keep their values. If one is wrong the plugin does not start, and
the log says why:

```
config.toml: tip_seconds must be a number, not "two"
```

## Events

Subscribe in `OnEnable`. Most things have two events:

- `PlayerHurting` comes **before**. `e.Cancel()` keeps it from happening, and the properties with a
  setter change it.
- `PlayerHurt` comes **after**, once it has really happened.

`Events.On<PlayerHurting>(e => ..., Priority.High)` decides who goes first when several plugins
listen to the same event. An event nobody listens to costs nothing.

## Changing the game

`Player`, `Item`, `Pickup`, `Door`, `Room` and the others can be kept and compared. Reading a
property asks the server and setting one changes the game:

```csharp
foreach (var player in Player.All)
{
    if (!player.IsScp || player.Health >= 100) continue;
    player.Heal(50);
    player.Hint("A plugin feels sorry for you.", 5);
}
Map.GetDoor("GATE_B")?.Lock(DoorLock.Admin);
Cassie.Say("pitch_0.9 attention", "Attention");
```

**Changes happen right after your code returns**, so `player.Health = 50` followed by
`player.Health` still gives the old value. Objects of things that are gone are harmless: they answer
with empty values and changes do nothing.

The classes `Server`, `Round`, `Map`, `Warhead`, `Decontamination`, `Cassie`, `Respawn`, `Scp914`,
`Scp079`, `Intercom` and `Settings` cover the rest. Whatever has no function of its own can be done
with a command, through `Server.RunCommand`.

## Commands

```csharp
Commands.Add(new Command("size")
{
    Aliases = ["scale"],
    Description = "Changes the size of players",
    Usage = "<player> <size>",
    Permission = "example.size",
}, call =>
{
    var size = call.Parse<float>(1, "size");
    foreach (var player in call.Players(0)) player.Scale = Vector3.One * size;
    return "Done.";
});
```

`call.Players`, `call.Parse` and `call.ParseEnum` answer with an error if the argument is missing or
wrong. `throw new CommandException("...")` answers with one of yours. `ForPlayers` makes a command
work in the console of the players, as `.size`.

## Time

There is one thread, the one of the game, and it goes on when your code returns:

```csharp
Timers.After(5, () => Log.Info("5 seconds later"));
Timers.Every(60, ShowTip).ThisRound();   // stops when the round restarts
await Timers.Delay(5);                   // in an async method or handler
```

`Thread`, `Task.Run` and `Task.Delay` do not work, and the compiler says so.

## Files and the web

A plugin only sees its two folders, `ConfigFolder` and `DataFolder`. `File`, `Directory` and `Path`
work there.

`Http` makes web requests while the game goes on, for example to a Discord webhook:

```csharp
using System.Text.Json.Nodes;

Events.RoundEnded += async e =>
{
    var message = new JsonObject { ["content"] = "The round is over." };
    var response = await Http.Post(Config.Webhook, message.ToJsonString());
    if (!response.IsSuccess) Log.Warn($"Discord answered {response.Status}: {response.Text}");
};
```

For your own classes `System.Text.Json` needs
[source generation](https://learn.microsoft.com/dotnet/standard/serialization/system-text-json/source-generation),
because there is no reflection. The same goes for NuGet packages: what works with Native AOT and
without threads or sockets usually works here too.

## Other plugins

`Server.Publish("topic", "text")` sends `Events.PluginMessage` to every plugin, also to the ones in
Rust, which read the text as a `String`.

## When something goes wrong

An exception goes to the log with the event it came from, and the plugin goes on. One that takes
more than 5 seconds, uses more than 512 MB or overflows its stack is stopped until
`plugins reload`. `plugins` shows how much memory and time every plugin takes.

`Log.Info`, `Log.Warn`, `Log.Error` and `Log.Debug` write in the log of the server, and so does
`Console.WriteLine`.

## What it costs

An event takes 1 to 2 µs to reach a plugin in C#, compared to 0.3 to 0.6 µs for one in Rust, plus
what the plugin does with it. One that does nothing takes 4 to 7 µs of every frame, which has
16,667. Every plugin needs about 14 MB of memory. The server compiles a new
file in about half a second and keeps the result in `plugins/.compiled`.

## Coming from EXILED or LabAPI

| There | Here |
|---|---|
| `Plugin<Config>`, `OnEnabled` / `Enable` | `Plugin<Config>`, `OnEnable` |
| `Exiled.Events.Handlers.Player.Hurting += ...` | `Events.PlayerHurting += ...` |
| `PlayerEvents.Hurting += ...` | `Events.PlayerHurting += ...` |
| `ev.IsAllowed = false` | `e.Cancel()` |
| `Player.List` | `Player.All` |
| `Player.Get("...")` | `Player.Select("...")`, `Player.ByUserId("...")` |
| `player.Role.Set(...)`, `player.SetRole(...)` | `player.SpawnAs(...)`, `player.SetRole(...)` |
| `player.AddItem(...)` | `player.GiveItem(...)` |
| `player.ShowHint(...)`, `player.SendHint(...)` | `player.Hint(...)` |
| `ICommand` with `[CommandHandler]` | `Commands.Add(...)` |
| `sender.CheckPermission("...")` | `Permission = "..."` in the command |
| `Timing.RunCoroutine`, `Timing.CallDelayed` | `Timers`, or `async` with `Timers.Delay` |
| `Vector3`, `Quaternion` of Unity | the ones of `System.Numerics`, and `Rotation.FromEuler` |
| `HttpClient`, `UnityWebRequest` | `Http` |
| Harmony patches, `Server.Host`, `ReferenceHub` | nothing: there is no such code to change |

## Other languages

Any language that makes WebAssembly components can do the same. The interface has two functions, in
[`sdk/plugin.wit`](../sdk/plugin.wit), and the bytes are described in
[`crates/sl-plugin/src/abi.rs`](../crates/sl-plugin/src/abi.rs).
[`crates/sl-csharp`](../crates/sl-csharp) shows how the C# side is made from the declarations in
Rust.

## License

The SDK and the example are under [0BSD](../crates/sl-plugin/LICENSE), like `sl-plugin`. Your plugin
can have any license.
