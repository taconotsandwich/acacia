#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Lifecycle hook emitted by the render pipeline during each frame and camera render.</summary>
public enum RenderPipelineEventKind : byte
{
    BeginFrameRendering = 0,
    EndFrameRendering = 1,
    BeginCameraRendering = 2,
    EndCameraRendering = 3,
}
