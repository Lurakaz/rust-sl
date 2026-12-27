namespace Patina;

/// <summary>Runs something later, or again and again.</summary>
public static class Timers
{
    private static readonly List<TimerHandle> all = [];
    internal static double Now;
    internal static uint Round;

    /// <summary>Runs <paramref name="action"/> once, in some seconds.</summary>
    public static TimerHandle After(float seconds, Action action) => Add(seconds, null, action);
    /// <summary>Runs <paramref name="action"/> every so many seconds, for the first time after them. 0 runs it every frame.</summary>
    public static TimerHandle Every(float seconds, Action action) => Add(seconds, Math.Max(seconds, 0), action);
    /// <summary>Waits without stopping the game: <c>await Timers.Delay(5);</c></summary>
    public static Task Delay(float seconds)
    {
        var done = new TaskCompletionSource();
        After(seconds, done.SetResult);
        return done.Task;
    }
    private static TimerHandle Add(float seconds, float? every, Action action)
    {
        var timer = new TimerHandle(Now + Math.Max(seconds, 0), every, action, Round);
        all.Add(timer);
        return timer;
    }

    internal static void Tick(double now, uint round)
    {
        (Now, Round) = (now, round);
        // The ones that start on the way wait for the next frame.
        foreach (var timer in all.ToArray())
        {
            if (timer.OnlyThisRound && timer.Round != round) timer.Cancel();
            if (timer.IsOver || timer.Due > now) continue;
            if (timer.Interval is { } every) timer.Due = Math.Max(timer.Due, now - every) + every;
            else timer.Cancel();
            try { timer.Action(); }
            catch (Exception e) { Log.Error($"a timer failed: {e}"); }
        }
        all.RemoveAll(static t => t.IsOver);
    }
    internal static void Clear() => all.Clear();
}

/// <summary>A timer that was started.</summary>
public sealed class TimerHandle
{
    internal double Due;
    internal readonly float? Interval;
    internal readonly Action Action;
    internal readonly uint Round;
    internal bool OnlyThisRound;
    internal TimerHandle(double due, float? interval, Action action, uint round) =>
        (Due, Interval, Action, Round) = (due, interval, action, round);

    /// <summary>Whether it ran for the last time or was cancelled.</summary>
    public bool IsOver { get; private set; }
    /// <summary>Stops the timer. Nothing happens if it is over.</summary>
    public void Cancel() => IsOver = true;
    /// <summary>Stops the timer when the round restarts.</summary>
    public TimerHandle ThisRound() { OnlyThisRound = true; return this; }
}

/// <summary>Brings what comes after an <c>await</c> back to the plugin, since there is only one thread.</summary>
internal sealed class Continuations : SynchronizationContext
{
    private readonly Queue<(SendOrPostCallback, object?)> waiting = [];
    public override void Post(SendOrPostCallback callback, object? state) => waiting.Enqueue((callback, state));
    public override void Send(SendOrPostCallback callback, object? state) => callback(state);
    public override SynchronizationContext CreateCopy() => this;
    public void Run()
    {
        while (waiting.TryDequeue(out var next))
        {
            try { next.Item1(next.Item2); }
            catch (Exception e) { Log.Error($"failed after an await: {e}"); }
        }
    }
}
