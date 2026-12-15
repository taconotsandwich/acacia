namespace Acacia.Engine;

public abstract class AcaciaScript2D : AcaciaScript, IComponent2D
{
    public Transform2D Transform2D { get; internal set; } = null!;
}
