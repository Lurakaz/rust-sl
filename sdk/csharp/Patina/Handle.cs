namespace Patina;

/// <summary>Something of the game: a player, a door, an item...</summary>
/// <remarks>Handles are small and can be stored. They belong to the current round. One whose object is gone answers with
/// empty values and ignores changes. Changes happen right after your code returns: a player whose <c>Health</c> you set
/// still has the old one until then.</remarks>
public abstract class Handle : IEquatable<Handle>
{
    /// <summary>The number the server knows it by.</summary>
    public uint Id { get; }
    private protected Handle(uint id) => Id = id;

    public bool Equals(Handle? other) => other is not null && other.Id == Id && other.GetType() == GetType();
    public override bool Equals(object? other) => Equals(other as Handle);
    public override int GetHashCode() => (int)Id;
    public static bool operator ==(Handle? a, Handle? b) => a is null ? b is null : a.Equals(b);
    public static bool operator !=(Handle? a, Handle? b) => !(a == b);
    public override string ToString() => $"{GetType().Name} {Id}";
}
