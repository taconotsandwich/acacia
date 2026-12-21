namespace Acacia.Engine.UI;

/// <summary>Which pointer buttons are held.</summary>
[Flags]
public enum UIPointerButtons : uint
{
    None = 0,
    Primary = 1u << 0,
    Secondary = 1u << 1,
    Auxiliary = 1u << 2,
    Back = 1u << 3,
    Forward = 1u << 4,
}
