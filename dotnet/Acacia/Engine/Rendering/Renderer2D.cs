namespace Acacia.Engine.Rendering;

public abstract partial class Renderer2D : Renderer, IComponent2D
{
    internal Renderer2D(EntityRef entity)
        : base(entity)
    {
        Transform2D = Transform2D.For(entity.Inner);
    }

    public Transform2D Transform2D { get; internal set; } = null!;
}
