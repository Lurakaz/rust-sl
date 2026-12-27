using System.Globalization;

namespace Patina;

/// <summary>Describes a command. It works in the Remote Admin panel and in the server console unless told otherwise.</summary>
public sealed class Command(string name)
{
    public string Name { get; } = name;
    /// <summary>Other names for the command.</summary>
    public IReadOnlyList<string> Aliases { get; init; } = [];
    /// <summary>The text <c>help</c> shows.</summary>
    public string Description { get; init; } = "";
    /// <summary>The arguments, like <c>&lt;player&gt; [amount]</c>.</summary>
    public string Usage { get; init; } = "";
    /// <summary>Only lets senders with this plugin permission use it. The server console always can.</summary>
    public string? Permission { get; init; }
    /// <summary>Whether it works in the Remote Admin panel and in the server console.</summary>
    public bool ForAdmins { get; init; } = true;
    /// <summary>Whether it works in the console of players, as <c>.name</c>.</summary>
    public bool ForPlayers { get; init; }
}

/// <summary>The answer of a command that did not work. It shows in red and does not go to the log.</summary>
public sealed class CommandException(string message) : Exception(message);

public static class Commands
{
    internal static readonly List<(Command Command, Func<CommandCall, string> Run)> All = [];

    /// <summary>Adds a command. What the function returns goes to whoever used it. Throw a <see cref="CommandException"/> to
    /// say what was wrong.</summary>
    public static void Add(Command command, Func<CommandCall, string> run)
    {
        if (Events.Closed) throw new InvalidOperationException("The server only learns about commands in OnEnable: add them there.");
        All.Add((command, run));
    }
    public static void Add(string name, string description, Func<CommandCall, string> run) =>
        Add(new Command(name) { Description = description }, run);
}

/// <summary>One use of a command.</summary>
public sealed class CommandCall
{
    internal CommandCall(Player? player, CommandOrigin origin, string name, List<string> args) =>
        (Player, Origin, Name, Args) = (player, origin, name, args);

    /// <summary>The player who typed it, or null for the server console.</summary>
    public Player? Player { get; }
    public CommandOrigin Origin { get; }
    /// <summary>The name or alias that was typed.</summary>
    public string Name { get; }
    public IReadOnlyList<string> Args { get; }

    /// <summary>An argument, or null if there are not that many.</summary>
    public string? Arg(int index) => index < Args.Count ? Args[index] : null;
    /// <summary>Reads an argument, like a number. If it is missing or wrong the sender gets to know <paramref name="name"/>.</summary>
    public T Parse<T>(int index, string name) where T : IParsable<T> =>
        T.TryParse(Need(index, name), CultureInfo.InvariantCulture, out var value) ? value : throw Invalid(index, name);
    /// <summary>Reads the name or number of a role, an item and so on.</summary>
    public T ParseEnum<T>(int index, string name) where T : struct, Enum =>
        Enum.TryParse<T>(Need(index, name), true, out var value) && Enum.IsDefined(value) ? value : throw Invalid(index, name);
    /// <summary>Every argument from <paramref name="index"/> on, joined with spaces.</summary>
    public string Rest(int index) => string.Join(' ', Args.Skip(index));
    /// <summary>The players an argument selects, like the game's own commands do: ids (<c>2.5.7</c>), names, user ids or
    /// <c>*</c> for everyone. <c>me</c> is the sender.</summary>
    public List<Player> Players(int index)
    {
        var text = Need(index, "player");
        var found = Player is not null && text.Equals("me", StringComparison.OrdinalIgnoreCase) ? [Player] : Patina.Player.Select(text);
        return found.Count > 0 ? found : throw new CommandException($"No player found: {text}");
    }
    /// <summary>The name of the sender, or <c>SERVER CONSOLE</c>.</summary>
    public string SenderName => Player?.Nickname ?? "SERVER CONSOLE";
    /// <summary>The server console has every permission.</summary>
    public bool HasPermission(string permission) => Player?.HasPermission(permission) ?? true;

    private string Need(int index, string name) => Arg(index) ?? throw new CommandException($"Missing argument: {name}");
    private CommandException Invalid(int index, string name) => new($"Invalid {name}: {Arg(index)}");
}
