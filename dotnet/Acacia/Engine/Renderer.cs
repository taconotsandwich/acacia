namespace Acacia.Engine;

public abstract partial class Renderer : Component
{
    internal Renderer(EntityRef entity) { Entity = entity; Transform = new Transform(entity.Inner); }

    /// <summary>Filtering layer used by camera culling and render systems.</summary>
    public int RenderingLayer
    {
        get => Node.Layer;
        set => Node.Layer = value;
    }
}
