using System.Numerics;

namespace Acacia.Engine.Tweening;

internal static class TweenGuards
{
    internal static void RequireEntity(EntityRef entity, string name) =>
        EntityGuards.EnsureAlive(entity.Inner);

    internal static float RequireDuration(float duration, string name) =>
        RuntimeReferenceGuards.RequireNonNegative(duration, name);

    internal static float RequireDelay(float delay, string name) =>
        RuntimeReferenceGuards.RequireNonNegative(delay, name);

    internal static float RequireDeltaTime(float deltaTime, string name) =>
        RuntimeReferenceGuards.RequireNonNegative(deltaTime, name);

    internal static void RequireVector3(Vector3 value, string name) =>
        RuntimeReferenceGuards.RequireFinite(value, name);

    internal static void RequireQuaternion(Quaternion value, string name)
    {
        RuntimeReferenceGuards.RequireFinite(new Vector4(value.X, value.Y, value.Z, value.W), name);
        if (value == default)
            throw new ArgumentOutOfRangeException(name, value, "A rotation quaternion must be nonzero.");
    }

    internal static void RequireVector4(Vector4 value, string name) =>
        RuntimeReferenceGuards.RequireFinite(value, name);

    internal static float RequireFloat(float value, string name) =>
        RuntimeReferenceGuards.RequireFinite(value, name);

    internal static void RequireEase(Ease ease, string name) =>
        EnumGuards.ThrowIfUndefined(ease, name);

    internal static void RequireLoopMode(LoopMode mode, string name) =>
        EnumGuards.ThrowIfUndefined(mode, name);

    internal static void RequireHandle(TweenHandle handle, string name)
    {
        if (handle == TweenHandle.Invalid)
            throw new ArgumentException($"{name} must be a valid tween handle.", name);
    }
}
