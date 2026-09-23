namespace Acacia.Engine.Timeline;

/// <summary>
/// Generates a typed timeline binder on a top-level partial class. The target must be
/// a public writable instance property or field on a Component, with a supported curve
/// type (float, Vector2, Vector3, Vector4, Quaternion or Color). Use nameof for the member name.
/// Register the generated binder through TimelineRegistry.Register before loading a track.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
public sealed class AnimationPropertyAttribute(Type componentType, string memberName) : Attribute
{
    public Type ComponentType { get; } = componentType;
    public string MemberName { get; } = memberName;
}
