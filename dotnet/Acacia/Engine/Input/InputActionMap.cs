namespace Acacia.Engine.Input;

/// <summary>A generated or manually declared input action map handle.</summary>
public readonly struct InputActionMap : IEquatable<InputActionMap>
{
    private readonly string? _name;
    public string Name => _name ?? string.Empty;
    public MapId Id { get; }

    internal InputActionMap(ulong id, string name)
    {
        Id = new(id);
        _name = name;
    }

    public bool Equals(InputActionMap other) => Id == other.Id;

    public override bool Equals(object? obj) => obj is InputActionMap other && Equals(other);

    public override int GetHashCode() => Id.GetHashCode();

    public static bool operator ==(InputActionMap left, InputActionMap right) => left.Equals(right);

    public static bool operator !=(InputActionMap left, InputActionMap right) => !left.Equals(right);
}
