#nullable enable

namespace Acacia.Engine.Lighting3D;

/// <summary><see cref="Shadows"/> refused an option and keeps the one it had.</summary>
public sealed class ShadowsException : InvalidOperationException
{
    /// <summary>The rule the option broke.</summary>
    public ShadowsError Error { get; }

    internal ShadowsException(ShadowsError error, string message)
        : base(message) => Error = error;
}
