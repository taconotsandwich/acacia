namespace Acacia.Engine.Rendering;

[NoRustTwin("Abstract C# base class forwarding Node.RenderLayers; Rust ECS components have no inheritance.")]
public abstract partial class Renderer : Component
{
    internal Renderer(Entity entity)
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
