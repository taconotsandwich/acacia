namespace Acacia.Engine;

[NoRustTwin("Rust declares components with the Component derive and has no base class")]
public abstract class Component2D : Component, IComponent2D
{
    private protected Component2D() { }

    public Transform2D Transform2D { get; internal set; } = null!;
}
