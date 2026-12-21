#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Payload delivered to <see cref="RenderPipelineEvents"/> subscribers.</summary>
public sealed class RenderPipelineEvent
{
    internal RenderPipelineEvent(RenderPipelineEventKind kind, AcaciaRenderCamera? camera)
    {
        Kind = kind;
        Camera = camera;
    }

    public RenderPipelineEventKind Kind { get; }

    public AcaciaRenderCamera? Camera { get; }
}
