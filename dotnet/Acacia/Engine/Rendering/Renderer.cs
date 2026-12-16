namespace Acacia.Engine.Rendering;

public abstract partial class Renderer : Component
{
    internal Renderer(EntityRef entity)
    {
        Entity = entity;
    }

    /// <summary>Filtering layer used by camera culling and render systems.</summary>
    public RenderLayerMask RenderLayers
    {
        get => Node.RenderLayers;
        set => Node.RenderLayers = value;
    }
}
