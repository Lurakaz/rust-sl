// `dotnet build` makes bin/MyPlugin.wasm. The guide is
// https://github.com/rustsl-labs/rust-sl/blob/main/docs/PLUGINS-CSHARP.md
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
