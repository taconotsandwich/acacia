namespace Acacia.Engine.Rendering;

[NoRustTwin("Abstract C# base class forwarding Transform2D; Rust ECS components have no inheritance.")]
public abstract partial class Renderer2D : Renderer, IComponent2D
{
    internal Renderer2D(Entity entity)
        : base(entity)
    {
        Transform2D = Transform2D.For(entity);
    }

    public Transform2D Transform2D { get; internal set; } = null!;
}
