using System.Numerics;

namespace Acacia.Engine.Tweening;

/// <summary>
/// Static entry point for creating tweens against an entity. Returns
/// <see cref="TweenHandle.Invalid"/> when the tween pool is exhausted or when
/// the native tween slot is otherwise unavailable. Invalid target entities
/// throw before the native call. Custom float and color tweens use
/// <see cref="TweenBinding"/> to address an arbitrary field on a registered
/// component.
/// </summary>
public static class Tween
{
    public static TweenHandle Position(EntityRef entity, Vector3 to, float duration)
    {
        TweenGuards.RequireVector3(to, nameof(to));
        TweenGuards.RequireDuration(duration, nameof(duration));
        TweenGuards.RequireEntity(entity, nameof(entity));
        unsafe
        {
            uint index = 0;
            uint generation = 0;
            StatusCode status = NativeMethods.acacia_tween_create_position(
                entity.Inner,
                to.X, to.Y, to.Z,
                duration,
                (IntPtr)(&index),
                (IntPtr)(&generation));
            return HandleOrInvalid(status, index, generation, "Tween.Position failed");
        }
    }

    public static TweenHandle Rotation(EntityRef entity, Quaternion to, float duration)
    {
        TweenGuards.RequireQuaternion(to, nameof(to));
        TweenGuards.RequireDuration(duration, nameof(duration));
        TweenGuards.RequireEntity(entity, nameof(entity));
        unsafe
        {
            uint index = 0;
            uint generation = 0;
            StatusCode status = NativeMethods.acacia_tween_create_rotation(
                entity.Inner,
                to.X, to.Y, to.Z, to.W,
                duration,
                (IntPtr)(&index),
                (IntPtr)(&generation));
            return HandleOrInvalid(status, index, generation, "Tween.Rotation failed");
        }
    }

    public static TweenHandle Scale(EntityRef entity, Vector3 to, float duration)
    {
        TweenGuards.RequireVector3(to, nameof(to));
        TweenGuards.RequireDuration(duration, nameof(duration));
        TweenGuards.RequireEntity(entity, nameof(entity));
        unsafe
        {
            uint index = 0;
            uint generation = 0;
            StatusCode status = NativeMethods.acacia_tween_create_scale(
                entity.Inner,
                to.X, to.Y, to.Z,
                duration,
                (IntPtr)(&index),
                (IntPtr)(&generation));
            return HandleOrInvalid(status, index, generation, "Tween.Scale failed");
        }
    }

    public static TweenHandle UniformScale(EntityRef entity, float to, float duration)
    {
        TweenGuards.RequireFloat(to, nameof(to));
        TweenGuards.RequireDuration(duration, nameof(duration));
        TweenGuards.RequireEntity(entity, nameof(entity));
        unsafe
        {
            uint index = 0;
            uint generation = 0;
            StatusCode status = NativeMethods.acacia_tween_create_uniform_scale(
                entity.Inner,
                to,
                duration,
                (IntPtr)(&index),
                (IntPtr)(&generation));
            return HandleOrInvalid(status, index, generation, "Tween.UniformScale failed");
        }
    }

    /// <summary>Tween a <c>float</c> field on a registered component to <paramref name="to"/> over <paramref name="duration"/> seconds.</summary>
    public static TweenHandle Float(EntityRef entity, TweenBinding binding, float to, float duration)
    {
        binding.Validate(nameof(binding));
        TweenGuards.RequireFloat(to, nameof(to));
        TweenGuards.RequireDuration(duration, nameof(duration));
        TweenGuards.RequireEntity(entity, nameof(entity));
        unsafe
        {
            uint index = 0;
            uint generation = 0;
            StatusCode status = NativeMethods.acacia_tween_create_float(
                entity.Inner,
                binding.ComponentType,
                binding.ByteOffset,
                to,
                duration,
                (IntPtr)(&index),
                (IntPtr)(&generation));
            return HandleOrInvalid(status, index, generation, "Tween.Float failed");
        }
    }

    /// <summary>Tween a <see cref="Vector4"/> color field on a registered component to <paramref name="to"/> over <paramref name="duration"/> seconds.</summary>
    public static TweenHandle Color(EntityRef entity, TweenBinding binding, Vector4 to, float duration)
    {
        binding.Validate(nameof(binding));
        TweenGuards.RequireVector4(to, nameof(to));
        TweenGuards.RequireDuration(duration, nameof(duration));
        TweenGuards.RequireEntity(entity, nameof(entity));
        unsafe
        {
            uint index = 0;
            uint generation = 0;
            StatusCode status = NativeMethods.acacia_tween_create_color(
                entity.Inner,
                binding.ComponentType,
                binding.ByteOffset,
                to.X, to.Y, to.Z, to.W,
                duration,
                (IntPtr)(&index),
                (IntPtr)(&generation));
            return HandleOrInvalid(status, index, generation, "Tween.Color failed");
        }
    }

    /// <summary>Kill every live tween targeting the given entity. No-op when the entity has none.</summary>
    public static void KillAll(EntityRef entity)
    {
        TweenGuards.RequireEntity(entity, nameof(entity));
        StatusCode status = NativeMethods.acacia_tween_kill_all_for_entity(entity.Inner);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Tween.KillAll failed", status));
    }

    /// <summary>Number of currently-live tweens across all entities.</summary>
    public static uint ActiveCount
    {
        get
        {
            unsafe
            {
                uint count = 0;
                StatusCode status = NativeMethods.acacia_tween_active_count((IntPtr)(&count));
                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(
                        NativeErrors.Describe("Tween.ActiveCount failed", status));
                return count;
            }
        }
    }

    private static TweenHandle HandleOrInvalid(
        StatusCode status, uint index, uint generation, string message)
    {
        if (status == StatusCode.Ok)
        {
            var handle = new TweenHandle(index, generation);
            if (handle == TweenHandle.Invalid)
                throw new InvalidOperationException($"{message}: native call returned the invalid handle sentinel with StatusCode.Ok.");
            return handle;
        }
        // PoolFull and EntityDead are recoverable: callers get an invalid
        // handle and continue. Other non-Ok codes are programmer bugs.
        if (status == StatusCode.PoolFull || status == StatusCode.EntityDead)
            return TweenHandle.Invalid;
        throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
