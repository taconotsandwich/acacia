namespace Acacia.Engine.UI;

/// <summary>Modifier keys held down when an action occurred.</summary>
[Flags]
public enum UIActionModifiers : uint
{
    None = 0,
    Shift = 1u << 0,
    Control = 1u << 1,
    Alt = 1u << 2,
    Meta = 1u << 3,
}
