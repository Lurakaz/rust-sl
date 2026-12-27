// Runs a plugin the way the server does it, with a server that only answers what the test tells it to.
using System.ComponentModel;
using System.Numerics;
using Patina;
using Patina.Hosting;

/// <summary>Has every type settings can be of.</summary>
public class TestConfig
{
    [Description("Two\nlines.")]
    public string Greeting { get; set; } = "Hi";
    public bool IsOn { get; set; } = true;
    public byte Small { get; set; } = 7;
    public long Big { get; set; } = -5_000_000_000;
    public float Tenth { get; set; } = 0.1f;
    public double Exact { get; set; } = 0.1;
    public int? Maybe { get; set; }
    public string? Nothing { get; set; }
    public ItemType Item { get; set; } = ItemType.Coin;
    public DoorLock Locks { get; set; } = DoorLock.Admin | DoorLock.Scp079;
    public Vector3 Place { get; set; } = new(1, 2.5f, 3);
    public Color Paint { get; set; } = Color.Red;
    public List<string> Names { get; set; } = ["a", "b"];
    public int[] Numbers { get; set; } = [1, 2];
    public HashSet<RoleTypeId> Roles { get; set; } = [RoleTypeId.Tutorial];
    public Dictionary<RoleTypeId, int> RoleHealth { get; set; } = new() { [RoleTypeId.Scp173] = 4500 };
    public Dictionary<int, string> ById { get; set; } = new() { [3] = "three" };
    public Reward ClassDReward { get; set; } = new() { Amount = 2 };
    public List<Reward> Rewards { get; set; } = [new() { Name = "first" }];
    public Spot Spot { get; set; } = new() { X = 1 };
    public int Twice => Small * 2;
    internal int Hidden { get; set; } = 1;
}
public class Reward
{
    public string Name { get; set; } = "none";
    public int Amount { get; set; } = 1;
    public List<Reward>? More { get; set; }
}
public struct Spot
{
    public int X { get; set; }
    public int Y { get; set; }
}

public class TestPlugin : Plugin<TestConfig>
{
    public static readonly List<string> Seen = [];
    public static TestPlugin? Last;

    public override void OnEnable()
    {
        Last = this;
        Seen.Add($"enabled in {ConfigFolder} and {DataFolder}");
        Action<PlayerJoined> removed = _ => Seen.Add("never");
        Events.PlayerJoined += removed;
        Events.PlayerJoined += Joined;
        Events.PlayerJoined -= removed;
        Events.On<PlayerHurting>(e => e.Cancel(), Priority.High);
        Events.PlayerLeft += _ => throw new InvalidOperationException("oops");
        Events.RoundRestarted += async _ =>
        {
            await Timers.Delay(5);
            Seen.Add("five seconds later");
            try { Seen.Add((await Http.Get("http://a")).Text); }
            catch (HttpRequestException e) { Seen.Add(e.Message); }
        };
        Commands.Add(new Command("add") { Aliases = ["plus"], Usage = "<a> <b>", Permission = "test.add", ForPlayers = true },
            call => $"{call.Parse<int>(0, "first") + call.Parse<int>(1, "second")} for {call.SenderName}");
        Commands.Add("item", "", call => $"{call.ParseEnum<ItemType>(0, "item")} {call.Rest(1)}");
        Timers.Every(10, () => Seen.Add("ten"));
        Timers.Every(10, () => Seen.Add("this round")).ThisRound();
    }
    private static void Joined(PlayerJoined e) => Seen.Add($"player {e.Player.Id}");
    public override void OnDisable() => Seen.Add("disabled");
}

static class PluginTests
{
    private const uint SendCall = 0xa753563f, DoneCall = 0x6b0da02a;
    private static readonly List<string> log = [];
    /// <summary>What config.toml says, or null if there is none.</summary>
    private static Value? file;
    private static List<Entry> defaults = [];
    private static byte[] httpAnswer = [];

    private static ReadOnlySpan<byte> Answer(uint id, ReadOnlySpan<byte> args)
    {
        var r = new Reader(args);
        var w = new Writer();
        switch (id)
        {
            case ConfigFile.LoadConfig:
                defaults = r.List(static (ref Reader r) => Entry.Read(ref r));
                w.UInt(0);
                Entry.Write(w, file is Value.Table table ? table.Entries : []);
                break;
            case SendCall:
                w.UInt(1);
                break;
            case DoneCall:
                return httpAnswer;
            default:
                // Only the log is left.
                log.Add($"{r.Byte()} {r.Text()}");
                break;
        }
        return w.Written;
    }
    private static byte[] Run(uint op, uint index = 0, Action<Writer>? write = null)
    {
        var (data, answer) = (new Writer(), new Writer());
        write?.Invoke(data);
        PluginEntry.Host.Run(op, index, data.Written, answer);
        return answer.Written.ToArray();
    }
    private static void Tick(double now, uint round) => Run(4, 0, w => { w.Double(now); w.UInt(round); });
    private static string Command(uint index, params string[] args)
    {
        var r = new Reader(Run(3, index, w =>
        {
            w.Bool(false);
            w.UInt((uint)CommandOrigin.ServerConsole);
            w.Text("add");
            w.UInt((uint)args.Length);
            foreach (var arg in args) w.Text(arg);
        }));
        return (r.UInt() == 0 ? "ok: " : "error: ") + r.Text();
    }
    private static void Same<T>(T expected, T found, [System.Runtime.CompilerServices.CallerArgumentExpression(nameof(found))] string what = "")
    {
        if (!EqualityComparer<T>.Default.Equals(expected, found)) throw new Exception($"{what} is\n{found}\nand not\n{expected}");
    }
    private static string Text(IEnumerable<Entry> entries) =>
        string.Join("; ", entries.Select(e => $"{e.Key}{(e.Comment is null ? "" : $" ({e.Comment})")} = {Text(e.Value)}"));
    private static string Text(Value value) => value switch
    {
        Value.List l => $"[{string.Join(", ", l.Values.Select(Text))}]",
        Value.Table t => $"{{{Text(t.Entries)}}}",
        _ => value.ToString(),
    };
    private static Value Table(params (string Key, Value Value)[] entries) =>
        new Value.Table([.. entries.Select(e => new Entry(e.Key, null, e.Value))]);
    private static Value List(params Value[] values) => new Value.List([.. values]);
    private static Value Of(string text) => new Value.Text(text);
    private static Value Of(long number) => new Value.Int(number);
    private static TestConfig Load(Value? content)
    {
        file = content;
        return ConfigFile.Load(converter!, new TestConfig());
    }
    private static string Problem(string key, Value value)
    {
        try { Load(Table((key, value))); }
        catch (ConfigException e) { return e.Message; }
        return "nothing";
    }
    private static Converter<TestConfig>? converter;

    public static void All()
    {
        Wire.Server = Answer;
        // The generated code keeps it to itself.
        converter = (Converter<TestConfig>)typeof(PluginEntry).GetProperty("Settings0", (System.Reflection.BindingFlags)(-1))!.GetValue(null)!;
        Settings();
        Life();
    }

    private static void Settings()
    {
        Load(null);
        Same("""
            greeting (Two
            lines.) = "Hi"; is_on = true; small = 7; big = -5000000000; tenth = 0.1; exact = 0.1; item = "Coin"; locks = "Admin, Scp079"; place = [1, 2.5, 3]; paint = "#ff0000"; names = ["a", "b"]; numbers = [1, 2]; roles = ["Tutorial"]; role_health = {Scp173 = 4500}; by_id = {3 = "three"}; class_d_reward = {name = "none"; amount = 2}; rewards = [{name = "first"; amount = 1}]; spot = {x = 1; y = 0}
            """.Replace("\r", ""), Text(defaults).Replace("Scp079, Admin", "Admin, Scp079"));

        // What the file does not say stays. Lists and dictionaries are taken as a whole.
        var c = Load(Table(("greeting", Of("Yo")), ("maybe", Of(3)), ("nothing", Of("some")), ("tenth", Of(2)), ("item", Of("medkit")),
            ("locks", Of("Admin")), ("place", List(Of(1), Of(2), new Value.Float(0.5))), ("paint", Of("#00ff0080")),
            ("names", List()), ("numbers", List(Of(9))), ("roles", List(Of("Scp173"), Of("Scp173"))),
            ("role_health", Table(("ClassD", Of(50)))), ("by_id", Table(("8", Of("eight")))), ("class_d_reward", Table(("name", Of("x")))),
            ("rewards", List(Table(("amount", Of(5))), Table(("more", List(Table(("name", Of("deep")))))))), ("spot", Table(("y", Of(4)))),
            ("typo", Of(1))));
        Same("Yo 3 some 2 Medkit Admin <1, 2, 0.5> #00ff0080", FormattableString.Invariant(
            $"{c.Greeting} {c.Maybe} {c.Nothing} {c.Tenth} {c.Item} {c.Locks} {c.Place} {c.Paint.ToHex()}"));
        Same((true, 7, -5_000_000_000), (c.IsOn, c.Small, c.Big));
        Same("0 9 Scp173", $"{c.Names.Count} {string.Join(",", c.Numbers)} {string.Join(",", c.Roles)}");
        Same((1, 50, "eight"), (c.RoleHealth.Count, c.RoleHealth[RoleTypeId.ClassD], c.ById[8]));
        Same(("x", 2), (c.ClassDReward.Name, c.ClassDReward.Amount));
        Same(("none", 5, "deep"), (c.Rewards[0].Name, c.Rewards[0].Amount, c.Rewards[1].More![0].Name));
        Same((1, 4), (c.Spot.X, c.Spot.Y));
        Same("2 config.toml: there is no setting called typo", log[^1]);

        Same("config.toml: greeting must be a text in quotes, not 1", Problem("greeting", Of(1)));
        Same("config.toml: small must be from 0 to 255, not 256", Problem("small", Of(256)));
        Same("config.toml: item: there is no ItemType called \"Sword\"", Problem("item", Of("Sword")));
        Same("config.toml: item: there is no ItemType called \"4000\"", Problem("item", Of("4000")));
        Same("config.toml: place must be a list of x, y and z, not a list", Problem("place", List(Of(1))));
        Same("config.toml: numbers[1] must be a whole number, not \"b\"", Problem("numbers", List(Of(1), Of("b"))));
        Same("config.toml: rewards[0].amount must be a whole number, not true", Problem("rewards", List(Table(("amount", new Value.Bool(true))))));
        Same("config.toml: role_health.Scp173 must be a whole number, not \"a\"", Problem("role_health", Table(("Scp173", Of("a")))));
    }

    private static void Life()
    {
        var r = new Reader(Run(0));
        Same(("Tests", "2.3.4", "Somebody", "Tests \"this\" and that"), (r.Text(), r.Text(), r.Text(), r.Text()));

        Action<Writer> start = w => { w.Text("/config"); w.Text("/data"); w.Double(100); w.UInt(1); };
        file = Table(("small", Of("x")));
        r = new Reader(Run(1, 0, start));
        Same((1u, "config.toml: small must be a whole number, not \"x\""), (r.UInt(), r.Text()));
        Same(0, TestPlugin.Seen.Count);

        file = Table(("greeting", Of("Hello")));
        r = new Reader(Run(1, 0, start));
        Same((0u, 4u), (r.UInt(), r.UInt()));
        uint Number<T>() where T : Event, IEvent<T> => T.Number;
        Same((Number<PlayerJoined>(), (byte)0), (r.UInt(), r.Byte()));
        Same((Number<PlayerHurting>(), (byte)1), (r.UInt(), r.Byte()));
        Same((Number<PlayerLeft>(), (byte)0), (r.UInt(), r.Byte()));
        Same((Number<RoundRestarted>(), (byte)0), (r.UInt(), r.Byte()));
        Same((2u, "add", 1u, "plus", ""), (r.UInt(), r.Text(), r.UInt(), r.Text(), r.Text()));
        Same(("<a> <b>", true, "test.add", true, true), (r.Text(), r.Bool(), r.Text(), r.Bool(), r.Bool()));
        Same(("item", 0u, "", "", false, true, false), (r.Text(), r.UInt(), r.Text(), r.Text(), r.Bool(), r.Bool(), r.Bool()));
        Same("Hello", TestPlugin.Last!.Config.Greeting);
        Same("enabled in /config and /data", TestPlugin.Seen[^1]);

        // Events: one that only looks, one that changes something and one that fails.
        Same(0, Run(2, 0, w => w.UInt(5)).Length);
        Same("player 5", TestPlugin.Seen[^1]);
        var hurting = new PlayerHurting { Player = new(1), Allowed = true, Damage = new() };
        var changed = new Reader(Run(2, 1, hurting.Write));
        static T Read<T>(ref Reader r) where T : Event, IEvent<T> => T.Read(ref r);
        Same(false, Read<PlayerHurting>(ref changed).Allowed);
        hurting.Cancel();
        Same(0, Run(2, 1, hurting.Write).Length);
        var failed = "";
        try { Run(2, 2); }
        catch (InvalidOperationException e) { failed = e.Message; }
        Same("oops", failed);
        var late = "";
        try { Events.PlayerJoined += _ => { }; }
        catch (InvalidOperationException e) { late = e.Message; }
        Same(true, late.Contains("OnEnable"));

        Same("ok: 5 for SERVER CONSOLE", Command(0, "2", "3"));
        Same("error: Missing argument: second", Command(0, "2"));
        Same("error: Invalid second: x", Command(0, "2", "x"));
        Same("ok: Medkit for you", Command(1, "medkit", "for", "you"));
        Same("error: Invalid item: 4000", Command(1, "4000"));

        // Timers count from 100, and an await goes on by itself.
        TestPlugin.Seen.Clear();
        Tick(104, 1);
        Run(2, 3);
        Tick(108.9, 1);
        Same("", string.Join(",", TestPlugin.Seen));
        Tick(109.5, 1);
        Same("five seconds later", string.Join(",", TestPlugin.Seen));
        var w = new Writer();
        w.UInt(1); w.UInt(1); w.UInt(0); w.UInt(200);
        w.UInt(2); w.Text("A"); w.Text("1"); w.Text("a"); w.Text("2");
        w.Bytes("yes"u8.ToArray());
        httpAnswer = w.Written.ToArray();
        Tick(110.5, 1);
        Same("five seconds later,ten,this round,yes", string.Join(",", TestPlugin.Seen));
        Tick(120.5, 2);
        Same("ten", TestPlugin.Seen[^1]);
        Same(2, TestPlugin.Seen.Count(s => s == "ten"));

        Console.WriteLine("to the log");
        Same("3 to the log", log[^1]);
        Run(5);
        Same("disabled", TestPlugin.Seen[^1]);
    }
}
