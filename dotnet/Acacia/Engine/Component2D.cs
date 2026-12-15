namespace Acacia.Engine;

public abstract class Component2D : Component, IComponent2D
{
    public Transform2D Transform2D { get; internal set; } = null!;
}
