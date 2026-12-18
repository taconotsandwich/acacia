namespace Acacia.Engine.Input;

/// <summary>Mouse entry point for diagnostic and rebinding code.</summary>
public static class Mouse
{
    public static MouseDevice Current { get; } = new();
}
