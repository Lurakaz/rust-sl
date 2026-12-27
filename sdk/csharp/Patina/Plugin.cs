namespace Patina;

/// <summary>The class every plugin has once. The server creates it when it starts or reloads its plugins.</summary>
/// <remarks>Everything runs on the thread of the game, one thing after another. What takes long stops the game, so wait
/// with <see cref="Timers"/>.</remarks>
public abstract class Plugin
{
    /// <summary>Subscribe to events and add commands here. The server learns about them right after it.</summary>
    public virtual void OnEnable() { }
    /// <summary>The server stops or reloads its plugins. Save here what should not be lost.</summary>
    public virtual void OnDisable() { }

    /// <summary>The folder of <c>config.toml</c>.</summary>
    public string ConfigFolder { get; internal set; } = "";
    /// <summary>A folder for the files of the plugin. It is empty at first and stays between updates.</summary>
    public string DataFolder { get; internal set; } = "";
}

/// <summary>A plugin with settings.</summary>
/// <remarks>The public properties of <typeparamref name="TConfig"/> become the keys of <c>config.toml</c>, so
/// <c>TipSeconds</c> is <c>tip_seconds</c>. The file starts with the values of a new object, and a
/// <c>[Description("...")]</c> becomes a comment. Keys that are missing in the file keep these values.</remarks>
public abstract class Plugin<TConfig> : Plugin where TConfig : class, new()
{
    /// <summary>What <c>config.toml</c> says. It is read before <see cref="Plugin.OnEnable"/>.</summary>
    public TConfig Config { get; internal set; } = new();
}
