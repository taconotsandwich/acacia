#nullable enable

namespace Acacia.Engine.Rendering2D;

/// <summary>Exception thrown when a <see cref="SpriteMask"/> property write fails validation.</summary>
public sealed class SpriteMaskException : InvalidOperationException
{
    /// <summary>The typed validation failure reported by the engine.</summary>
    public SpriteMaskError Error { get; }

    internal SpriteMaskException(SpriteMaskError error, string message)
        : base(message)
    {
        Error = error;
    }
}
