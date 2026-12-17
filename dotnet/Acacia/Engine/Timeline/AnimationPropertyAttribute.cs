namespace Acacia.Engine.Timeline;

/// <summary>
/// Generates a typed timeline binder on a top-level partial class. The target must be
/// a public writable instance property or field on a Component, with a supported curve
/// type (float, Vector2, Vector3, Vector4, Quaternion or Color) or discrete type (bool, int, an
/// enum or AssetRef&lt;T&gt;, whose keys step). Use nameof for the member name.
/// The generated track registers itself when its assembly loads: a timeline names it by the
/// class's full type name, and its clips are keyframed curves of the member's value type.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
[NoRustTwin("Rust declares no animation property attribute.")]
public sealed class AnimationPropertyAttribute(Type componentType, string memberName) : Attribute
{
    public Type ComponentType { get; } = componentType;
    public string MemberName { get; } = memberName;
}
