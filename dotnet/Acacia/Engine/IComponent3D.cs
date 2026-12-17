namespace Acacia.Engine;

[NoRustTwin("Rust declares components with the Component derive and has no base class")]
public interface IComponent3D
{
    Transform3D Transform3D { get; }
}
