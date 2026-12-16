namespace Acacia.Engine.Rendering;

public abstract partial class Renderer3D : Renderer, IComponent3D
{
    internal Renderer3D(EntityRef entity)
        : base(entity)
    {
        Transform3D = Transform3D.For(entity.Inner);
    }

    public Transform3D Transform3D { get; internal set; } = null!;
}
