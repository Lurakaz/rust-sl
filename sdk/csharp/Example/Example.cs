/// <summary>An example plugin: greetings, kill streaks, a command, a timer and a menu.</summary>
public class Example : Plugin<Config>
{
    private const int Heal = 1;
    /// <summary>Kills without dying, by user id.</summary>
    private readonly Dictionary<string, int> streaks = [];
    private int nextTip;

    public override void OnEnable()
    {
        Events.PlayerJoined += Joined;
        Events.PlayerDied += Died;
        Events.PlayerChangedSetting += SettingChanged;
        Events.PlayerReceivingLoadout += e =>
        {
            if (e.Player.Role == RoleTypeId.ClassD) e.Items.AddRange(Config.ClassDItems);
        };
        // Doors never close on dummies.
        Events.PlayerInteractingDoor += e =>
        {
            if (e.Player.IsDummy) e.CanOpen = true;
        };
        Events.RoundRestarted += _ => streaks.Clear();

        Commands.Add(new Command("size")
        {
            Description = "Changes the size of players",
            Usage = "<player> <size>",
            Permission = "example.size",
        }, ChangeSize);
        Commands.Add(new Command("streak") { Description = "Shows your kill streak", ForAdmins = false, ForPlayers = true }, call =>
        {
            var player = call.Player ?? throw new CommandException("Only players have one.");
            return $"{streaks.GetValueOrDefault(player.UserId)} kill(s)";
        });

        Settings.Define([
            Setting.Header("Example"),
            Setting.Keybind(Heal, "Use a medkit at once", 'h', "Needs a medkit."),
        ]);
        if (Config.Tips.Count > 0) Timers.Every(Config.TipSeconds, ShowTip);
        Log.Info($"the streak announcement needs {Config.Streak} kills");
    }
    public override void OnDisable() => Log.Info("bye");

    private void Joined(PlayerJoined e) =>
        e.Player.Broadcast(Config.Greeting.Replace("{name}", e.Player.Name), 8);

    private void Died(PlayerDied e)
    {
        streaks.Remove(e.Player.UserId);
        // Players with Do Not Track must not have anything stored.
        if (e.Attacker is not { DoNotTrack: false } attacker || attacker == e.Player) return;
        var kills = streaks[attacker.UserId] = streaks.GetValueOrDefault(attacker.UserId) + 1;
        if (kills == Config.Streak) Cassie.Say("danger", $"{attacker.Name} has {kills} kills", true);
    }

    private void SettingChanged(PlayerChangedSetting e)
    {
        if (e.Id != Heal || e.Answer is not SettingAnswer.Keybind { Value: true }) return;
        if (e.Player.Items.Find(i => i.Kind == ItemType.Medkit) is not { } medkit) return;
        medkit.Remove();
        e.Player.Heal(65);
    }

    private static string ChangeSize(CommandCall call)
    {
        var players = call.Players(0);
        var size = call.Parse<float>(1, "size");
        if (size is not (>= 0.1f and <= 5)) throw new CommandException("The size goes from 0.1 to 5.");
        foreach (var player in players) player.Scale = Vector3.One * size;
        return $"Changed the size of {players.Count} player(s).";
    }

    private void ShowTip()
    {
        var tip = Config.Tips[nextTip++ % Config.Tips.Count];
        foreach (var player in Player.All) player.Hint(tip, 6);
    }
}
