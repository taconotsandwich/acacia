using System.Numerics;

namespace Acacia.Engine.Tweening;

/// <summary>Immediate playback conveniences over immutable native clips.</summary>
public static partial class Tween
{
    public static TweenHandle To<T>(TweenTarget<T> target, T to, double duration, TweenSettings? settings = null)
        where T : unmanaged
    {
        settings ??= TweenSettings.Default;
        if (target.Binding is { Transform: { } property } binding && settings.Curve is null)
            return StartTransform<T>(binding.Entity, property, to, duration, settings);
        return TweenClip.To(target, to, duration, settings).Play();
    }

    // Plain tweens skip the clip, its encoded definition and its native handle,
    // none of which a start nothing replays would use again.
    private const byte WritesTransform = 0,
        WritesField = 1,
        OnlyWaits = 2;

    private static TweenHandle StartTransform<T>(
        EntityRef entity,
        TweenTransformProperty property,
        T to,
        double duration,
        TweenSettings settings
    )
        where T : unmanaged
    {
        TweenSettings.RequireTime(duration, nameof(duration));
        settings.Validate(duration);
        var request = Writing(entity, to, duration, settings);
        request.Target = WritesTransform;
        request.Property = (byte)property;
        return Start(request);
    }

    private static TweenHandle StartField<T>(
        EntityRef entity,
        TweenBinding<T> binding,
        T to,
        double duration,
        TweenSettings? settings
    )
        where T : unmanaged
    {
        settings ??= TweenSettings.Default;
        if (settings.Curve is not null)
            return To(TweenTargets.Component(entity, binding), to, duration, settings);
        TweenTargets.RequireEntityIdentity(entity);
        binding.Validate();
        TweenSettings.RequireTime(duration, nameof(duration));
        settings.Validate(duration);
        var request = Writing(entity, to, duration, settings);
        request.Target = WritesField;
        request.Component = binding.ComponentType;
        request.ByteOffset = binding.ByteOffset;
        return Start(request);
    }

    /// <summary>Waits for <paramref name="duration"/> seconds, for attaching completion callbacks to.</summary>
    public static TweenHandle Delay(double duration)
    {
        TweenSettings.RequireTime(duration, nameof(duration));
        var request = Timing(duration, TweenSettings.Default);
        request.Target = OnlyWaits;
        return Start(request);
    }

    private static unsafe FfiTweenStart Timing(double duration, TweenSettings settings)
    {
        var request = new FfiTweenStart
        {
            Duration = duration,
            Cycles = settings.Cycles,
            Delay = settings.Delay,
            TimeScale = settings.TimeScale,
            EaseTag = settings.Ease.Wire.Tag,
            EaseA = settings.Ease.Wire.A,
            EaseB = settings.Ease.Wire.B,
            EaseC = settings.Ease.Wire.C,
            EaseD = settings.Ease.Wire.D,
            CycleMode = (byte)settings.CycleMode,
            Clock = settings.Clock.NativeKind,
            UpdatePhase = (byte)settings.UpdatePhase,
            Conflict = (byte)settings.Conflict,
        };
        if (settings.Clock.NativeKind == 3 && settings.Clock.ClockId is { } clockName)
        {
            int written = System.Text.Encoding.UTF8.GetBytes(clockName, new Span<byte>(request.ClockName, 64));
            request.ClockNameLen = (byte)written;
        }
        return request;
    }

    private static FfiTweenStart Writing<T>(EntityRef entity, T to, double duration, TweenSettings settings)
        where T : unmanaged
    {
        var request = Timing(duration, settings);
        var packed = TweenTypedValue<T>.Pack(to);
        request.EntityBits = entity.Inner.Bits;
        request.ToX = packed.X;
        request.ToY = packed.Y;
        request.ToZ = packed.Z;
        request.ToW = packed.W;
        request.ValueShape = (byte)TweenTypedValue<T>.Shape;
        return request;
    }

    private static unsafe TweenHandle Start(FfiTweenStart request)
    {
        FfiTweenId played = default;
        TweenLease.Check(NativeMethods.acacia_tween_start((IntPtr)(&request), (IntPtr)(&played)));
        return new(new TweenId(played.Session, played.Index, played.Generation));
    }

    public static TweenHandle Position(EntityRef entity, Vector3 to, double duration, TweenSettings? settings = null)
    {
        TweenGuards.RequireVector3(to, nameof(to));
        RequireCreation(entity, duration);
        return StartOrClip(
            entity,
            TweenTransformProperty.LocalPosition3D,
            TweenTargets.LocalPosition3D,
            to,
            duration,
            settings
        );
    }

    public static TweenHandle Rotation(EntityRef entity, Quaternion to, double duration, TweenSettings? settings = null)
    {
        TweenGuards.RequireQuaternion(to, nameof(to));
        RequireCreation(entity, duration);
        return StartOrClip(
            entity,
            TweenTransformProperty.LocalRotation3D,
            TweenTargets.LocalRotation3D,
            to,
            duration,
            settings
        );
    }

    public static TweenHandle Scale(EntityRef entity, Vector3 to, double duration, TweenSettings? settings = null)
    {
        TweenGuards.RequireVector3(to, nameof(to));
        RequireCreation(entity, duration);
        return StartOrClip(
            entity,
            TweenTransformProperty.LocalScale3D,
            TweenTargets.LocalScale3D,
            to,
            duration,
            settings
        );
    }

    public static TweenHandle UniformScale(EntityRef entity, float to, double duration, TweenSettings? settings = null)
    {
        TweenGuards.RequireFloat(to, nameof(to));
        RequireCreation(entity, duration);
        return To(TweenTargets.UniformScale3D(entity), to, duration, settings);
    }

    public static TweenHandle Float(
        EntityRef entity,
        TweenBinding<float> binding,
        float to,
        double duration,
        TweenSettings? settings = null
    ) => StartField(entity, binding, to, duration, settings);

    public static TweenHandle Color(
        EntityRef entity,
        TweenBinding<Mathematics.Color> binding,
        Mathematics.Color to,
        double duration,
        TweenSettings? settings = null
    ) => StartField(entity, binding, to, duration, settings);

    public static TweenHandle Color(
        EntityRef entity,
        TweenBinding<Vector4> binding,
        Vector4 to,
        double duration,
        TweenSettings? settings = null
    )
    {
        TweenGuards.RequireVector4(to, nameof(to));
        return StartField(entity, binding, to, duration, settings);
    }

    public static void KillAll(EntityRef entity)
    {
        TweenTargets.RequireEntityIdentity(entity);
        TweenLease.Check(NativeMethods.acacia_tween_kill_all(entity.Inner));
    }

    public static unsafe uint ActiveCount
    {
        get
        {
            uint count = 0;
            TweenLease.Check(NativeMethods.acacia_tween_active_count((IntPtr)(&count)));
            return count;
        }
    }

    private static TweenHandle StartOrClip<T>(
        EntityRef entity,
        TweenTransformProperty property,
        Func<EntityRef, TweenTarget<T>> target,
        T to,
        double duration,
        TweenSettings? settings
    )
        where T : unmanaged
    {
        settings ??= TweenSettings.Default;
        return settings.Curve is null
            ? StartTransform(entity, property, to, duration, settings)
            : TweenClip.To(target(entity), to, duration, settings).Play();
    }

    private static void RequireCreation(EntityRef entity, double duration)
    {
        TweenSettings.RequireTime(duration, nameof(duration));
        TweenGuards.RequireEntity(entity, nameof(entity));
    }
}
