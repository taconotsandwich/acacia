#nullable enable

namespace Acacia.Engine.Rendering2D;

/// <summary>Exception thrown when a <see cref="SpriteRenderer"/> property write fails validation.</summary>
public sealed class SpriteRendererException : InvalidOperationException
{
    /// <summary>The typed validation failure reported by the engine.</summary>
    public SpriteRendererError Error { get; }

    internal SpriteRendererException(SpriteRendererError error, string message)
        : base(message)
    {
        Error = error;
    }
}
