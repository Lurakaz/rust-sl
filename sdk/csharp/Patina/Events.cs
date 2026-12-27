namespace Patina;

/// <summary>Something that happened or is about to happen.</summary>
public abstract class Event
{
    private protected Event() { }
    internal abstract void Write(Writer w);
}
/// <summary>Something that is about to happen and can be kept from it.</summary>
public abstract class CancellableEvent : Event
{
    private protected CancellableEvent() { }
    /// <summary>False if somebody cancelled this.</summary>
    public bool Allowed { get; set; }
    /// <summary>Keeps this from happening.</summary>
    public void Cancel() => Allowed = false;
}
/// <summary>What every event says about itself. Only the ones of the server have it.</summary>
public interface IEvent<T> where T : Event, IEvent<T>
{
    internal static abstract uint Number { get; }
    internal static abstract bool CanChange { get; }
    internal static abstract T Read(ref Reader r);
}

/// <summary>Who gets an event first. The last one sees what everybody else changed and has the last word.</summary>
public enum Priority : sbyte
{
    Lowest = -2,
    Low,
    Normal,
    High,
    Highest,
}

public static partial class Events
{
    internal sealed record Handler(uint Event, Priority Priority, Delegate Source, Run Run);
    /// <summary>Writes the event if the handler changed it, and nothing otherwise.</summary>
    internal delegate void Run(ReadOnlySpan<byte> data, Writer answer);
    /// <summary>The server knows handlers by their place. A removed one leaves its place empty.</summary>
    internal static readonly List<Handler?> Handlers = [];
    /// <summary>Whether the server knows about the handlers already.</summary>
    internal static bool Closed;

    /// <summary>Like <c>Events.Name += handler</c>, with a priority.</summary>
    public static void On<T>(Action<T> handler, Priority priority = Priority.Normal) where T : Event, IEvent<T>
    {
        if (Closed) throw new InvalidOperationException("The server only learns about handlers in OnEnable: subscribe there.");
        Handlers.Add(new(T.Number, priority, handler, (data, answer) =>
        {
            var reader = new Reader(data);
            var ev = T.Read(ref reader);
            handler(ev);
            if (!T.CanChange) return;
            ev.Write(answer);
            if (answer.Written.SequenceEqual(data)) answer.Clear();
        }));
    }
    /// <summary>Like <c>Events.Name -= handler</c>.</summary>
    public static void Off<T>(Action<T> handler) where T : Event, IEvent<T>
    {
        var index = Handlers.FindLastIndex(h => h is not null && h.Event == T.Number && h.Source.Equals(handler));
        if (index >= 0) Handlers[index] = null;
    }
}
