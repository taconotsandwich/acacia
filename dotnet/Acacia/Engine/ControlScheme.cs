using Acacia.Shared;

namespace Acacia.Engine;

/// <summary>
/// An input control scheme declared in project settings. Handles come from the
/// generated <c>ControlSchemes</c> class; two handles are equal when their ids are.
/// </summary>
public readonly struct ControlScheme : IEquatable<ControlScheme>
{
    private readonly string? _name;

    internal ControlScheme(ulong id, string name)
    {
        Id = id;
        _name = name;
    }

    /// <summary>The scheme of bindings that name no scheme.</summary>
    public static ControlScheme None => default;

    /// <summary>The xxh64 of the scheme name.</summary>
    public ulong Id { get; }

    /// <summary>The scheme name, as declared in project settings.</summary>
    public string Name => _name ?? string.Empty;

    /// <summary>The handle of a scheme the native side reports by name; <see cref="None"/> for an empty name.</summary>
    internal static ControlScheme FromName(string name) =>
        string.IsNullOrEmpty(name)
            ? None
            : new ControlScheme(XxHash64.HashUtf8(name), name);

    public bool Equals(ControlScheme other) => Id == other.Id;

    public override bool Equals(object? obj) => obj is ControlScheme other && Equals(other);

    public override int GetHashCode() => Id.GetHashCode();

    public static bool operator ==(ControlScheme left, ControlScheme right) => left.Equals(right);

    public static bool operator !=(ControlScheme left, ControlScheme right) => !left.Equals(right);

    public override string ToString() => Name;
}

/// <summary>Describes a control scheme change.</summary>
public readonly record struct ControlSchemeChanged(InputUser User, ControlScheme Previous, ControlScheme Current);
