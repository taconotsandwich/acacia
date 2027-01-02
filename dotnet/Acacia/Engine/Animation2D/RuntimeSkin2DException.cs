namespace Acacia.Engine.Animation2D;

/// <summary>A <see cref="RuntimeSkin2D"/> could not be made or changed.</summary>
public sealed class RuntimeSkin2DException : InvalidOperationException
{
    /// <summary>Why the call was refused.</summary>
    public RuntimeSkin2DError Error { get; }

    internal RuntimeSkin2DException(RuntimeSkin2DError error, string message)
        : base(message) => Error = error;
}
