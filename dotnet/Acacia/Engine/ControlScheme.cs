namespace Acacia.Engine;

/// <summary>A named input control scheme.</summary>
public readonly record struct ControlScheme
{
    private readonly string? _name;
    public string Name => _name ?? string.Empty;
    public ControlScheme(string name) => _name = string.IsNullOrEmpty(name) ? null : name;
    public static ControlScheme None => default;
    public static ControlScheme KeyboardMouse { get; } = new("KeyboardMouse");
    public static ControlScheme Gamepad { get; } = new("Gamepad");
    public static ControlScheme Touch { get; } = new("Touch");
    public bool IsEmpty => Name.Length == 0;
    public override string ToString() => Name;
}

/// <summary>Describes a control scheme change.</summary>
public readonly record struct ControlSchemeChanged(ControlScheme Previous, ControlScheme Current);
