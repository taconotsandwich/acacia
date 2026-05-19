namespace Acacia.Engine;

/// <summary>A named input control scheme.</summary>
public readonly record struct ControlScheme(string Name)
{
    public static ControlScheme KeyboardMouse { get; } = new("keyboard_mouse");
    public static ControlScheme Gamepad { get; } = new("gamepad");
    public static ControlScheme Touch { get; } = new("touch");

    public bool IsEmpty => string.IsNullOrEmpty(Name);

    public override string ToString() => Name;
}

/// <summary>Describes a control scheme change.</summary>
public readonly record struct ControlSchemeChanged(ControlScheme Scheme);
