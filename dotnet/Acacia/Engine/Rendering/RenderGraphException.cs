#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Exception thrown when a <see cref="RenderGraph"/> or pass builder operation fails.</summary>
public sealed class RenderGraphException : InvalidOperationException
{
    /// <summary>Why the operation failed.</summary>
    public RenderGraphError Error { get; }

    internal RenderGraphException(RenderGraphError error, string message)
        : base(message)
    {
        Error = error;
    }
}
