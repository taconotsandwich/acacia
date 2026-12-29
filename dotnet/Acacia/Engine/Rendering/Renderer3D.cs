namespace Acacia.Engine.Rendering;

[NoRustTwin("Abstract C# base class forwarding Transform3D; Rust ECS components have no inheritance.")]
public abstract partial class Renderer3D : Renderer, IComponent3D
{
    internal Renderer3D(Entity entity)
        : base(entity)
    {
        Transform3D = Transform3D.For(entity);
    }

    public Transform3D Transform3D { get; internal set; } = null!;
}
