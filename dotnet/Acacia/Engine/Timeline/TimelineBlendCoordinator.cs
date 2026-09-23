using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Process-wide accumulator that lets multiple <see cref="TimelinePlayer"/>s drive the same
/// property on the same entity with weighted blending. Players post their sampled values
/// during <c>Update</c>; <see cref="Flush"/> normalizes and applies them during
/// <c>LateUpdate</c>.
/// </summary>
/// <remarks>
/// <para>
/// Spec: the design notes section 8.4. Blending is per-(entity, track-type-id): tracks
/// of the same <see cref="TrackTypeId"/> on the same entity coalesce into one blend pool.
/// </para>
/// <para>
/// Blend formulas:
/// <list type="bullet">
/// <item><description><c>float</c>, <c>Vector2</c>, <c>Vector3</c> and <c>Vector4</c>: weighted sum
/// normalized by total weight.</description></item>
/// <item><description><c>Color</c>: the same normalized weighted sum taken in linear light --
/// RGB is decoded from sRGB before weighting and encoded back when applied, alpha is weighted
/// as authored -- the space color curves interpolate in.</description></item>
/// <item><description><c>Quaternion</c>: chained weighted slerp -- start with the first quat,
/// slerp toward each subsequent quat with alpha = newWeight / (accumWeight + newWeight),
/// then accumWeight += newWeight. Matches Unreal's animation-layer blend order.</description></item>
/// <item><description><c>bool</c>, <c>int</c>, enums and <see cref="AssetRef{T}"/>: not blended.
/// The post with the highest weight is applied; an equal weight goes to the later post.</description></item>
/// </list>
/// </para>
/// </remarks>
public static class TimelineBlendCoordinator
{
    private readonly record struct BlendKey(ulong EntityBits, string PropertyPath);

    private interface IBlendAccumulator
    {
        void Apply();
    }

    private sealed class Vec2Accumulator : IBlendAccumulator
    {
        public Vector2 Sum;
        public float TotalWeight;
        public ITrackBinder<Vector2>? Binder;
        public EntityRef Entity;

        public void Apply()
        {
            if (TotalWeight <= 0f || Binder is null) return;
            Binder.Apply(Entity, Sum / TotalWeight);
        }
    }

    private sealed class Vec3Accumulator : IBlendAccumulator
    {
        public Vector3 Sum;
        public float TotalWeight;
        public ITrackBinder<Vector3>? Binder;
        public EntityRef Entity;

        public void Apply()
        {
            if (TotalWeight <= 0f || Binder is null) return;
            Binder.Apply(Entity, Sum / TotalWeight);
        }
    }

    private sealed class Vec4Accumulator : IBlendAccumulator
    {
        public Vector4 Sum;
        public float TotalWeight;
        public ITrackBinder<Vector4>? Binder;
        public EntityRef Entity;

        public void Apply()
        {
            if (TotalWeight <= 0f || Binder is null) return;
            Binder.Apply(Entity, Sum / TotalWeight);
        }
    }

    private sealed class ColorAccumulator : IBlendAccumulator
    {
        public Vector4 LinearSum;
        public float TotalWeight;
        public ITrackBinder<Color>? Binder;
        public EntityRef Entity;

        public void Apply()
        {
            if (TotalWeight <= 0f || Binder is null) return;
            Binder.Apply(Entity, LinearColor.ToColor(LinearSum / TotalWeight));
        }
    }

    private sealed class FloatAccumulator : IBlendAccumulator
    {
        public float Sum;
        public float TotalWeight;
        public ITrackBinder<float>? Binder;
        public EntityRef Entity;

        public void Apply()
        {
            if (TotalWeight <= 0f || Binder is null) return;
            Binder.Apply(Entity, Sum / TotalWeight);
        }
    }

    private sealed class QuatAccumulator : IBlendAccumulator
    {
        public Quaternion Current = Quaternion.Identity;
        public float TotalWeight;
        public ITrackBinder<Quaternion>? Binder;
        public EntityRef Entity;
        public bool HasFirst;

        public void Push(Quaternion value, float weight)
        {
            if (!HasFirst)
            {
                Current = value;
                TotalWeight = weight;
                HasFirst = true;
                return;
            }
            float combined = TotalWeight + weight;
            if (combined <= 0f) return;
            float alpha = weight / combined;
            Current = Quaternion.Slerp(Current, value, alpha);
            TotalWeight = combined;
        }

        public void Apply()
        {
            if (TotalWeight <= 0f || !HasFirst || Binder is null) return;
            Binder.Apply(Entity, Current);
        }
    }

    private sealed class DiscreteSelection<T>(EntityRef entity, T value, float weight, ITrackBinder<T> binder)
        : IBlendAccumulator
    {
        public float Weight => weight;

        public void Apply() => binder.Apply(entity, value);
    }

    private static readonly Dictionary<BlendKey, IBlendAccumulator> Pending = new();

    /// <summary>
    /// Post a Vec3 value from a value-track sample. <paramref name="propertyPath"/> is the
    /// stable identifier of the target property (from <see cref="ITrackBinder.PropertyPath"/>);
    /// posts sharing a <c>(entity, propertyPath)</c> pair combine into one weighted blend.
    /// </summary>
    public static void PostVec3(
        EntityRef entity, string propertyPath, Vector3 value, float weight, ITrackBinder<Vector3> binder)
    {
        if (weight <= 0f) return;
        ArgumentNullException.ThrowIfNull(propertyPath);
        var key = new BlendKey(entity.Inner.Bits, propertyPath);
        if (Pending.TryGetValue(key, out var entry) && entry is Vec3Accumulator acc)
        {
            acc.Sum += value * weight;
            acc.TotalWeight += weight;
        }
        else
        {
            Pending[key] = new Vec3Accumulator
            {
                Entity = entity,
                Binder = binder,
                Sum = value * weight,
                TotalWeight = weight,
            };
        }
    }

    /// <summary>Post a Vector2 value from a value-track sample.</summary>
    public static void PostVec2(
        EntityRef entity, string propertyPath, Vector2 value, float weight, ITrackBinder<Vector2> binder)
    {
        if (weight <= 0f) return;
        ArgumentNullException.ThrowIfNull(propertyPath);
        var key = new BlendKey(entity.Inner.Bits, propertyPath);
        if (Pending.TryGetValue(key, out var entry) && entry is Vec2Accumulator acc)
        {
            acc.Sum += value * weight;
            acc.TotalWeight += weight;
        }
        else
        {
            Pending[key] = new Vec2Accumulator
            {
                Entity = entity,
                Binder = binder,
                Sum = value * weight,
                TotalWeight = weight,
            };
        }
    }

    /// <summary>Post a Vector4 value from a value-track sample.</summary>
    public static void PostVec4(
        EntityRef entity, string propertyPath, Vector4 value, float weight, ITrackBinder<Vector4> binder)
    {
        if (weight <= 0f) return;
        ArgumentNullException.ThrowIfNull(propertyPath);
        var key = new BlendKey(entity.Inner.Bits, propertyPath);
        if (Pending.TryGetValue(key, out var entry) && entry is Vec4Accumulator acc)
        {
            acc.Sum += value * weight;
            acc.TotalWeight += weight;
        }
        else
        {
            Pending[key] = new Vec4Accumulator
            {
                Entity = entity,
                Binder = binder,
                Sum = value * weight,
                TotalWeight = weight,
            };
        }
    }

    /// <summary>Post a float value from a value-track sample.</summary>
    public static void PostFloat(
        EntityRef entity, string propertyPath, float value, float weight, ITrackBinder<float> binder)
    {
        if (weight <= 0f) return;
        ArgumentNullException.ThrowIfNull(propertyPath);
        var key = new BlendKey(entity.Inner.Bits, propertyPath);
        if (Pending.TryGetValue(key, out var entry) && entry is FloatAccumulator acc)
        {
            acc.Sum += value * weight;
            acc.TotalWeight += weight;
        }
        else
        {
            Pending[key] = new FloatAccumulator
            {
                Entity = entity,
                Binder = binder,
                Sum = value * weight,
                TotalWeight = weight,
            };
        }
    }

    /// <summary>Post a Quaternion value from a value-track sample.</summary>
    public static void PostQuaternion(
        EntityRef entity, string propertyPath, Quaternion value, float weight, ITrackBinder<Quaternion> binder)
    {
        if (weight <= 0f) return;
        ArgumentNullException.ThrowIfNull(propertyPath);
        var key = new BlendKey(entity.Inner.Bits, propertyPath);
        if (Pending.TryGetValue(key, out var entry) && entry is QuatAccumulator acc)
        {
            acc.Push(value, weight);
        }
        else
        {
            var fresh = new QuatAccumulator { Entity = entity, Binder = binder };
            fresh.Push(value, weight);
            Pending[key] = fresh;
        }
    }

    /// <summary>
    /// Post a Color value from a value-track sample. The weighted sum is taken in linear light
    /// and encoded back to sRGB when the blend is applied.
    /// </summary>
    public static void PostColor(
        EntityRef entity, string propertyPath, Color value, float weight, ITrackBinder<Color> binder)
    {
        if (weight <= 0f) return;
        ArgumentNullException.ThrowIfNull(propertyPath);
        var key = new BlendKey(entity.Inner.Bits, propertyPath);
        Vector4 linear = LinearColor.FromColor(value);
        if (Pending.TryGetValue(key, out var entry) && entry is ColorAccumulator acc)
        {
            acc.LinearSum += linear * weight;
            acc.TotalWeight += weight;
        }
        else
        {
            Pending[key] = new ColorAccumulator
            {
                Entity = entity,
                Binder = binder,
                LinearSum = linear * weight,
                TotalWeight = weight,
            };
        }
    }

    /// <summary>
    /// Post a discrete value (<c>bool</c>, <c>int</c>, an enum or an <see cref="AssetRef{T}"/>).
    /// Discrete posts sharing a <c>(entity, propertyPath)</c> pair are not blended: the post with
    /// the highest weight is applied through its own <paramref name="binder"/>, and an equal
    /// weight goes to the later post.
    /// </summary>
    public static void PostDiscrete<T>(
        EntityRef entity, string propertyPath, T value, float weight, ITrackBinder<T> binder)
    {
        if (weight <= 0f) return;
        ArgumentNullException.ThrowIfNull(propertyPath);
        ArgumentNullException.ThrowIfNull(binder);
        var key = new BlendKey(entity.Inner.Bits, propertyPath);
        if (Pending.TryGetValue(key, out var entry) && entry is DiscreteSelection<T> held && held.Weight > weight)
            return;
        Pending[key] = new DiscreteSelection<T>(entity, value, weight, binder);
    }

    /// <summary>
    /// Apply every pending blend and clear the queue. Called by <see cref="TimelinePlayer"/>'s
    /// <c>LateUpdate</c>; multiple players in the same frame each call Flush, but the first
    /// flush clears the queue so subsequent calls are no-ops.
    /// </summary>
    public static void Flush()
    {
        foreach (var entry in Pending.Values)
            entry.Apply();
        Pending.Clear();
    }

    internal static void ResetForPlayExit() => Pending.Clear();

    /// <summary>Test helper: drop any pending posts without applying them.</summary>
    internal static void ResetForTests() => ResetForPlayExit();

    /// <summary>Test helper: how many distinct blend pools are currently pending.</summary>
    internal static int PendingPoolCount => Pending.Count;
}
