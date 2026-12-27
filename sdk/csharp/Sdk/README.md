# Patina

Patina is the plugin API of [rust-sl](https://github.com/rustsl-labs/rust-sl), a server for SCP: Secret Laboratory written in Rust. This package makes plugins in C#.

```xml
<Project Sdk="Patina/1.6.0" />
```

```csharp
public class Hello : Plugin
{
    public override void OnEnable() =>
        Events.PlayerJoined += e => e.Player.Broadcast($"Welcome, {e.Player.Name}!", 8);
}
```

`dotnet build` makes `bin/Hello.wasm`. Put it in `plugins/global` of the server and use `plugins reload`.

The guide is in [docs/PLUGINS-CSHARP.md](https://github.com/rustsl-labs/rust-sl/blob/main/docs/PLUGINS-CSHARP.md).
