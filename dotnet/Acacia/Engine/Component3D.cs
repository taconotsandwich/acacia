namespace Acacia.Engine;

[NoRustTwin("Rust declares components with the Component derive and has no base class")]
public abstract class Component3D : Component, IComponent3D
{
    private protected Component3D() { }

    public Transform3D Transform3D { get; internal set; } = null!;
}
