using System.Numerics;

namespace Acacia.Engine.Tweening;

internal static class TweenGuards
{
    internal static void RequireEntity(EntityRef entity, string name)
    {
        try
        {
            EntityGuards.EnsureAlive(entity.Inner);
        }
        catch (InvalidEntityException error)
        {
            throw new TweenException(TweenError.MissingBinding, error.Message);
        }
    }

    internal static float RequireDuration(float duration, string name)
    {
        TweenSettings.RequireTime(duration, name);
        return duration;
    }

    internal static float RequireDelay(float delay, string name)
    {
        TweenSettings.RequireTime(delay, name);
        return delay;
    }

    internal static float RequireDeltaTime(float deltaTime, string name)
    {
        TweenSettings.RequireTime(deltaTime, name);
        return deltaTime;
    }

    internal static void RequireVector3(Vector3 value, string name) => RequireVector4(new(value, 0), name);

    internal static void RequireQuaternion(Quaternion value, string name)
    {
        RequireVector4(new(value.X, value.Y, value.Z, value.W), name);
        if (value == default)
            throw new TweenException(TweenError.InvalidValue, "A rotation quaternion must be nonzero.");
    }

    internal static void RequireVector4(Vector4 value, string name)
    {
        if (
            !float.IsFinite(value.X)
            || !float.IsFinite(value.Y)
            || !float.IsFinite(value.Z)
            || !float.IsFinite(value.W)
        )
            throw new TweenException(TweenError.InvalidValue, $"{name} must be finite.");
    }

    internal static float RequireFloat(float value, string name)
    {
        if (!float.IsFinite(value))
            throw new TweenException(TweenError.InvalidValue, $"{name} must be finite.");
        return value;
    }

    internal static void RequireEase(Ease ease, string name)
    {
        if (!ease.IsValid)
            throw TweenErrors.Create(TweenError.InvalidValue, name, "Invalid Ease configuration.");
    }

    internal static void RequireLoopMode(LoopMode mode, string name) => TweenErrors.RequireEnum(mode, name);

    internal static void RequireHandle(TweenHandle handle, string name)
    {
        if (handle == TweenHandle.Invalid)
            throw new TweenException(TweenError.InvalidHandle, $"{name} must be a valid tween handle.");
    }
}
