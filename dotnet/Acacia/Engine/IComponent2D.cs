namespace Acacia.Engine;

[NoRustTwin("Rust declares components with the Component derive and has no base class")]
public interface IComponent2D
{
    Transform2D Transform2D { get; }
}
