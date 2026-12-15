namespace Acacia.Engine;

public abstract class Component3D : Component, IComponent3D
{
    public Transform3D Transform3D { get; internal set; } = null!;
}
