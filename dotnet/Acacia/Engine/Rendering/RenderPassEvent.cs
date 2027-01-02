#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// A point in a renderer's frame where render features draw. Serialized by name
/// so injection points can grow between existing events without breaking files.
/// </summary>
public enum RenderPassEvent : byte
{
    BeforeRendering,
    Shadows,
    PrePasses,
    GBuffer,
    AfterGBuffer,
    DeferredLights,
    Opaques,
    AfterOpaques,
    Skybox,
    Transparents,
    AfterTransparents,
    PostProcessing,
    AfterPostProcessing,
    UI,
    AfterUI,
    Composite,
    AfterComposite,
    AfterRendering,
}
