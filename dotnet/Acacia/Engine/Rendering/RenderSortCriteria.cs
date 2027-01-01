#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Draw sorting policy for <see cref="RendererListDesc"/>.</summary>
public enum RenderSortCriteria : byte
{
    /// <summary>The order of opaque geometry: by pipeline and material, near first.</summary>
    CommonOpaque = 0,

    /// <summary>The order of transparent geometry: far first.</summary>
    CommonTransparent = 1,
    FrontToBack = 2,
    BackToFront = 3,

    /// <summary>The order the renderers were collected in.</summary>
    None = 4,
}
