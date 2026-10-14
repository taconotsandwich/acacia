using System.Numerics;

namespace Acacia.Engine.Tweening;

/// <summary>Immediate playback conveniences over immutable native clips.</summary>
public static class Tween
{
    public static TweenHandle To<T>(TweenTarget<T> target, T to, double duration,
        TweenSettings? settings = null) where T : unmanaged => TweenClip.To(target, to, duration, settings).Play();

    public static TweenHandle Position(EntityRef entity, Vector3 to, double duration, TweenSettings? settings = null)
    {
        TweenGuards.RequireVector3(to, nameof(to)); RequireCreation(entity, duration);
        return To(TweenTargets.LocalPosition3D(entity), to, duration, settings);
    }
    public static TweenHandle Rotation(EntityRef entity, Quaternion to, double duration, TweenSettings? settings = null)
    {
        TweenGuards.RequireQuaternion(to, nameof(to)); RequireCreation(entity, duration);
        return To(TweenTargets.LocalRotation3D(entity), to, duration, settings);
    }
    public static TweenHandle Scale(EntityRef entity, Vector3 to, double duration, TweenSettings? settings = null)
    {
        TweenGuards.RequireVector3(to, nameof(to)); RequireCreation(entity, duration);
        return To(TweenTargets.LocalScale3D(entity), to, duration, settings);
    }
    public static TweenHandle UniformScale(EntityRef entity, float to, double duration, TweenSettings? settings = null)
    {
        TweenGuards.RequireFloat(to, nameof(to)); RequireCreation(entity, duration);
        return To(TweenTargets.UniformScale3D(entity), to, duration, settings);
    }
    public static TweenHandle Float(EntityRef entity, TweenBinding<float> binding, float to, double duration, TweenSettings? settings = null)
        => To(TweenTargets.Component(entity, binding), to, duration, settings);
    public static TweenHandle Color(EntityRef entity, TweenBinding<Mathematics.Color> binding, Mathematics.Color to, double duration, TweenSettings? settings = null)
        => To(TweenTargets.Component(entity, binding), to, duration, settings);
    public static TweenHandle Color(EntityRef entity, TweenBinding<Vector4> binding, Vector4 to, double duration, TweenSettings? settings = null)
    {
        TweenGuards.RequireVector4(to, nameof(to));
        return To(TweenTargets.Component(entity, binding), to, duration, settings);
    }
    public static void KillAll(EntityRef entity)
    {
        TweenTargets.RequireEntityIdentity(entity);
        TweenLease.Check(NativeMethods.acacia_tween_kill_all_for_entity(entity.Inner));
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
    private static void RequireCreation(EntityRef entity, double duration)
    {
        TweenSettings.RequireTime(duration, nameof(duration));
        TweenGuards.RequireEntity(entity, nameof(entity));
    }
}
