namespace Acacia.Engine.Input;

/// <summary>Keyboard entry point for diagnostic and rebinding code.</summary>
public static class Keyboard
{
    public static KeyboardDevice Current { get; } = new();
}
