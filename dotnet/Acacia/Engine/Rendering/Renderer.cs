namespace Acacia.Engine.Rendering;

public abstract partial class Renderer : Component
{
    internal Renderer(EntityRef entity) { Entity = entity; }


    /// <summary>Filtering layer used by camera culling and render systems.</summary>
    public RenderLayerMask RenderLayers
    {
        get => Node.RenderLayers;
        set => Node.RenderLayers = value;
    }
}

public abstract partial class Renderer3D : Renderer, IComponent3D
{
    internal Renderer3D(EntityRef entity) : base(entity)
    {
        Transform3D = Transform3D.For(entity.Inner);
    }

    public Transform3D Transform3D { get; internal set; } = null!;
}

public abstract partial class Renderer2D : Renderer, IComponent2D
{
    internal Renderer2D(EntityRef entity) : base(entity)
    {
        Transform2D = Transform2D.For(entity.Inner);
    }

    public Transform2D Transform2D { get; internal set; } = null!;
}
