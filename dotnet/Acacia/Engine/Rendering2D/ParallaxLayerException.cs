#nullable enable

namespace Acacia.Engine.Rendering2D;

/// <summary>Exception thrown when a <see cref="ParallaxLayer"/> property write fails validation.</summary>
public sealed class ParallaxLayerException : InvalidOperationException
{
    /// <summary>The typed validation failure reported by the engine.</summary>
    public ParallaxLayerError Error { get; }

    internal ParallaxLayerException(ParallaxLayerError error, string message)
        : base(message)
    {
        Error = error;
    }
}
