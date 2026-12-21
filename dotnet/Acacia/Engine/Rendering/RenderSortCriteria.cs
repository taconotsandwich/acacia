#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Draw sorting policy for <see cref="RendererListDesc"/>.</summary>
public enum RenderSortCriteria : byte
{
    None = 0,
    CommonOpaque = 1,
    CommonTransparent = 2,
    FrontToBack = 3,
    BackToFront = 4,
}
