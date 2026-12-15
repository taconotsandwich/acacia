namespace Acacia.Engine;

public abstract class AcaciaScript3D : AcaciaScript, IComponent3D
{
    public Transform3D Transform3D { get; internal set; } = null!;
}
