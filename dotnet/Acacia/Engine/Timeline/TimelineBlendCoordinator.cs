using System.Numerics;
using Acacia.Engine.CompilerServices;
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
/// Blending is per-(entity, property path): posts with the same
/// <see cref="ITrackBinder.PropertyPath"/> on the same entity coalesce into one blend pool, and
/// the first value type posted to a pool keeps it.
/// </para>
/// <para>
/// A player owns every property it posts, across frames, until it releases it. The first owner
/// captures the value the property had through <see cref="ITrackBinder{T}.TryRead"/>, and when
/// the last owner releases the property that value is written back. Posts from user code own
/// nothing.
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
internal static partial class TimelineBlendCoordinator
{
    internal readonly record struct BlendKey(ulong EntityBits, string PropertyPath);

    private interface IBlendAccumulator
    {
        Type ValueType { get; }

        void Apply();
    }

    private sealed class Vec2Accumulator : IBlendAccumulator
    {
        public Type ValueType => typeof(Vector2);
        public Vector2 Sum;
        public float TotalWeight;
        public ITrackBinder<Vector2>? Binder;
        public EntityRef Entity;

        public void Apply()
        {
            if (TotalWeight <= 0f || Binder is null)
                return;
            Binder.Apply(Entity, Sum / TotalWeight);
        }
    }

    private sealed class Vec3Accumulator : IBlendAccumulator
    {
        public Type ValueType => typeof(Vector3);
        public Vector3 Sum;
        public float TotalWeight;
        public ITrackBinder<Vector3>? Binder;
        public EntityRef Entity;

        public void Apply()
        {
            if (TotalWeight <= 0f || Binder is null)
                return;
            Binder.Apply(Entity, Sum / TotalWeight);
        }
    }

    private sealed class Vec4Accumulator : IBlendAccumulator
    {
        public Type ValueType => typeof(Vector4);
        public Vector4 Sum;
        public float TotalWeight;
        public ITrackBinder<Vector4>? Binder;
        public EntityRef Entity;

        public void Apply()
        {
            if (TotalWeight <= 0f || Binder is null)
                return;
            Binder.Apply(Entity, Sum / TotalWeight);
        }
    }

    private sealed class ColorAccumulator : IBlendAccumulator
    {
        public Type ValueType => typeof(Color);
        public Vector4 LinearSum;
        public float TotalWeight;
        public ITrackBinder<Color>? Binder;
        public EntityRef Entity;

        public void Apply()
        {
            if (TotalWeight <= 0f || Binder is null)
                return;
            Binder.Apply(Entity, Color.FromLinear(LinearSum / TotalWeight));
        }
    }

    private sealed class FloatAccumulator : IBlendAccumulator
    {
        public Type ValueType => typeof(float);
        public float Sum;
        public float TotalWeight;
        public ITrackBinder<float>? Binder;
        public EntityRef Entity;

        public void Apply()
        {
            if (TotalWeight <= 0f || Binder is null)
                return;
            Binder.Apply(Entity, Sum / TotalWeight);
        }
    }

    private sealed class QuatAccumulator : IBlendAccumulator
    {
        public Type ValueType => typeof(Quaternion);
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
            if (combined <= 0f)
                return;
            float alpha = weight / combined;
            Current = Quaternion.Slerp(Current, value, alpha);
            TotalWeight = combined;
        }

        public void Apply()
        {
            if (TotalWeight <= 0f || !HasFirst || Binder is null)
                return;
            Binder.Apply(Entity, Current);
        }
    }

    private sealed class DiscreteSelection<T>(EntityRef entity, T value, float weight, ITrackBinder<T> binder)
        : IBlendAccumulator
    {
        public Type ValueType => typeof(T);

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
        EntityRef entity,
        string propertyPath,
        Vector3 value,
        float weight,
        ITrackBinder<Vector3> binder
    )
    {
        if (weight <= 0f)
            return;
        ArgumentNullException.ThrowIfNull(propertyPath);
        var key = new BlendKey(entity.Inner.Bits, propertyPath);
        if (!TryAccept(key, typeof(Vector3), out Vec3Accumulator? acc))
            return;
        if (acc is null)
            Pending[key] = acc = new Vec3Accumulator { Entity = entity, Binder = binder };
        acc.Sum += value * weight;
        acc.TotalWeight += weight;
    }

    /// <summary>Post a Vector2 value from a value-track sample.</summary>
    public static void PostVec2(
        EntityRef entity,
        string propertyPath,
        Vector2 value,
        float weight,
        ITrackBinder<Vector2> binder
    )
    {
        if (weight <= 0f)
            return;
        ArgumentNullException.ThrowIfNull(propertyPath);
        var key = new BlendKey(entity.Inner.Bits, propertyPath);
        if (!TryAccept(key, typeof(Vector2), out Vec2Accumulator? acc))
            return;
        if (acc is null)
            Pending[key] = acc = new Vec2Accumulator { Entity = entity, Binder = binder };
        acc.Sum += value * weight;
        acc.TotalWeight += weight;
    }

    /// <summary>Post a Vector4 value from a value-track sample.</summary>
    public static void PostVec4(
        EntityRef entity,
        string propertyPath,
        Vector4 value,
        float weight,
        ITrackBinder<Vector4> binder
    )
    {
        if (weight <= 0f)
            return;
        ArgumentNullException.ThrowIfNull(propertyPath);
        var key = new BlendKey(entity.Inner.Bits, propertyPath);
        if (!TryAccept(key, typeof(Vector4), out Vec4Accumulator? acc))
            return;
        if (acc is null)
            Pending[key] = acc = new Vec4Accumulator { Entity = entity, Binder = binder };
        acc.Sum += value * weight;
        acc.TotalWeight += weight;
    }

    /// <summary>Post a float value from a value-track sample.</summary>
    public static void PostFloat(
        EntityRef entity,
        string propertyPath,
        float value,
        float weight,
        ITrackBinder<float> binder
    )
    {
        if (weight <= 0f)
            return;
        ArgumentNullException.ThrowIfNull(propertyPath);
        var key = new BlendKey(entity.Inner.Bits, propertyPath);
        if (!TryAccept(key, typeof(float), out FloatAccumulator? acc))
            return;
        if (acc is null)
            Pending[key] = acc = new FloatAccumulator { Entity = entity, Binder = binder };
        acc.Sum += value * weight;
        acc.TotalWeight += weight;
    }

    /// <summary>Post a Quaternion value from a value-track sample.</summary>
    public static void PostQuaternion(
        EntityRef entity,
        string propertyPath,
        Quaternion value,
        float weight,
        ITrackBinder<Quaternion> binder
    )
    {
        if (weight <= 0f)
            return;
        ArgumentNullException.ThrowIfNull(propertyPath);
        var key = new BlendKey(entity.Inner.Bits, propertyPath);
        if (!TryAccept(key, typeof(Quaternion), out QuatAccumulator? acc))
            return;
        if (acc is null)
            Pending[key] = acc = new QuatAccumulator { Entity = entity, Binder = binder };
        acc.Push(value, weight);
    }

    /// <summary>
    /// Post a Color value from a value-track sample. The weighted sum is taken in linear light
    /// and encoded back to sRGB when the blend is applied.
    /// </summary>
    public static void PostColor(
        EntityRef entity,
        string propertyPath,
        Color value,
        float weight,
        ITrackBinder<Color> binder
    )
    {
        if (weight <= 0f)
            return;
        ArgumentNullException.ThrowIfNull(propertyPath);
        var key = new BlendKey(entity.Inner.Bits, propertyPath);
        if (!TryAccept(key, typeof(Color), out ColorAccumulator? acc))
            return;
        if (acc is null)
            Pending[key] = acc = new ColorAccumulator { Entity = entity, Binder = binder };
        acc.LinearSum += value.ToLinear() * weight;
        acc.TotalWeight += weight;
    }

    /// <summary>
    /// Post a discrete value (<c>bool</c>, <c>int</c>, an enum or an <see cref="AssetRef{T}"/>).
    /// Discrete posts sharing a <c>(entity, propertyPath)</c> pair are not blended: the post with
    /// the highest weight is applied through its own <paramref name="binder"/>, and an equal
    /// weight goes to the later post.
    /// </summary>
    public static void PostDiscrete<T>(
        EntityRef entity,
        string propertyPath,
        T value,
        float weight,
        ITrackBinder<T> binder
    )
    {
        if (weight <= 0f)
            return;
        ArgumentNullException.ThrowIfNull(propertyPath);
        ArgumentNullException.ThrowIfNull(binder);
        var key = new BlendKey(entity.Inner.Bits, propertyPath);
        if (!TryAccept(key, typeof(T), out DiscreteSelection<T>? held))
            return;
        if (held is not null && held.Weight > weight)
            return;
        Pending[key] = new DiscreteSelection<T>(entity, value, weight, binder);
    }

    /// <summary>
    /// Whether a post of <paramref name="valueType"/> to <paramref name="key"/> is accepted, with
    /// the pending entry it joins, or null when none is pending. A post of another value type than
    /// the one the key holds is reported and dropped.
    /// </summary>
    private static bool TryAccept<TAccumulator>(BlendKey key, Type valueType, out TAccumulator? accumulator)
        where TAccumulator : class, IBlendAccumulator
    {
        accumulator = null;
        if (!Pending.TryGetValue(key, out var entry))
            return OwnerAccepts(key, valueType);
        accumulator = entry as TAccumulator;
        if (accumulator is null)
            ReportMismatch(key, entry.ValueType, valueType);
        return accumulator is not null;
    }

    /// <summary>
    /// Apply every pending blend and clear the queue. Called by <see cref="TimelinePlayer"/>'s
    /// <c>LateUpdate</c>; multiple players in the same frame each call Flush, but the first
    /// flush clears the queue so subsequent calls are no-ops. An <c>Apply</c> that throws does
    /// not stop the others: the queue is still cleared, then the failure is rethrown.
    /// </summary>
    public static void Flush()
    {
        var failures = new CallbackFailures();
        foreach (var entry in Pending.Values)
        {
            try
            {
                entry.Apply();
            }
            catch (Exception exception)
            {
                failures.Add(exception);
            }
        }
        Pending.Clear();
        failures.ThrowIfAny();
    }

    /// <summary>Drop pending posts, owners and reported mismatches without restoring anything.</summary>
    internal static void ResetForPlayExit()
    {
        _checkpointGeneration++;
        Pending.Clear();
        Owned.Clear();
        ReportedMismatches.Clear();
    }

    /// <summary>Test helper: drop any pending posts without applying them.</summary>
    internal static void ResetForTests() => ResetForPlayExit();

    /// <summary>Test helper: how many distinct blend pools are currently pending.</summary>
    internal static int PendingPoolCount => Pending.Count;

    private static ulong _checkpointGeneration;

    internal static CheckpointOwnership CaptureOwnership(IReadOnlyList<TimelinePlayer> players) => new(players);

    internal sealed class CheckpointOwnership
    {
        private readonly HashSet<TimelinePlayer> _players;
        private readonly Dictionary<BlendKey, Ownership> _saved = new();
        private readonly Dictionary<BlendKey, Action> _values = new();
        private readonly ulong _generation = _checkpointGeneration;

        internal CheckpointOwnership(IReadOnlyList<TimelinePlayer> players)
        {
            _players = new(players, ReferenceEqualityComparer.Instance);
            Validate();
            foreach (var (key, record) in Owned)
            {
                if (!record.Owners.Overlaps(_players))
                    continue;
                var copy = new Ownership(record.ValueType, record.Restore, record.CaptureCurrent);
                copy.Owners.UnionWith(record.Owners);
                _saved.Add(key, copy);
                _values.Add(
                    key,
                    record.CaptureCurrent()
                        ?? throw new InvalidOperationException(
                            $"Cannot checkpoint unreadable property '{key.PropertyPath}'."
                        )
                );
            }
        }

        internal void Validate()
        {
            if (_generation != _checkpointGeneration)
                throw new InvalidOperationException("Timeline play session ended since capture.");
            if (Pending.Count != 0)
                throw new InvalidOperationException("Flush timeline properties before capture or restore.");
            foreach (var (key, record) in Owned)
            {
                if (
                    (record.Owners.Overlaps(_players) || _saved.ContainsKey(key)) && !record.Owners.IsSubsetOf(_players)
                )
                    throw new InvalidOperationException(
                        $"Checkpoint must include every owner of '{key.PropertyPath}'."
                    );
            }
            foreach (var (key, record) in _saved)
                if (record.CaptureCurrent() is null)
                    throw new InvalidOperationException(
                        $"Checkpoint property '{key.PropertyPath}' is no longer available."
                    );
        }

        internal void Restore(ref CallbackFailures failures)
        {
            foreach (var (key, record) in Owned.ToArray())
            {
                if (!record.Owners.Overlaps(_players))
                    continue;
                Owned.Remove(key);
                if (_saved.ContainsKey(key))
                    continue;
                try
                {
                    record.Restore?.Invoke();
                }
                catch (Exception exception)
                {
                    failures.Add(exception);
                }
            }
            foreach (var (key, record) in _saved)
            {
                var copy = new Ownership(record.ValueType, record.Restore, record.CaptureCurrent);
                copy.Owners.UnionWith(record.Owners);
                Owned[key] = copy;
                try
                {
                    _values[key]();
                }
                catch (Exception exception)
                {
                    failures.Add(exception);
                }
            }
        }
    }

    private static readonly Dictionary<BlendKey, Ownership> Owned = new();
    private static readonly HashSet<BlendKey> ReportedMismatches = new();

    // Unit tests capture value type mismatches here instead of calling the native log.
    private static Action<string> _errorSink = LogError;

    internal static void SetErrorSinkForTests(Action<string>? errorSink) => _errorSink = errorSink ?? LogError;

    private static void LogError(string message) => Debug.LogError(message, "Timeline");

    /// <summary>
    /// The players that drive one property, its value type, and how to write back the value the
    /// first of them found; null when the binder could not read it.
    /// </summary>
    private sealed class Ownership(Type valueType, Action? restore, Func<Action?> captureCurrent)
    {
        public readonly HashSet<TimelinePlayer> Owners = new(ReferenceEqualityComparer.Instance);

        public Type ValueType => valueType;

        public Action? Restore => restore;
        public Func<Action?> CaptureCurrent => captureCurrent;
    }

    /// <summary>
    /// Make <paramref name="owner"/> an owner of the property <paramref name="binder"/> writes on
    /// <paramref name="entity"/>, before it posts this frame's value. The first owner captures the
    /// property's current value. Returns false, after reporting, when the property holds another
    /// value type, and the post must be dropped.
    /// </summary>
    internal static bool Claim<T>(TimelinePlayer owner, EntityRef entity, ITrackBinder<T> binder, out BlendKey key)
    {
        string propertyPath = binder.PropertyPath;
        ArgumentNullException.ThrowIfNull(propertyPath);
        key = new BlendKey(entity.Inner.Bits, propertyPath);
        if (Owned.TryGetValue(key, out var record))
        {
            if (record.ValueType != typeof(T))
            {
                ReportMismatch(key, record.ValueType, typeof(T));
                return false;
            }
            record.Owners.Add(owner);
            return true;
        }
        if (Pending.TryGetValue(key, out var entry) && entry.ValueType != typeof(T))
        {
            ReportMismatch(key, entry.ValueType, typeof(T));
            return false;
        }

        Action? restore = null;
        if (binder.TryRead(entity, out var original))
        {
            // A target destroyed or stripped of the component since is left alone.
            restore = () =>
            {
                if (binder.TryRead(entity, out _))
                    binder.Apply(entity, original);
            };
        }
        record = new Ownership(typeof(T), restore, () =>
        {
            if (!binder.TryRead(entity, out var value))
                return null;
            return () => binder.Apply(entity, value);
        });
        record.Owners.Add(owner);
        Owned[key] = record;
        return true;
    }

    /// <summary>
    /// Remove <paramref name="owner"/> from the owners of <paramref name="key"/>. The last owner
    /// to leave drops this frame's pending post and writes back the captured value right away,
    /// so a player that claims the property later in the frame captures that value again.
    /// </summary>
    internal static void Release(TimelinePlayer owner, BlendKey key, ref CallbackFailures failures)
    {
        if (!Owned.TryGetValue(key, out var record) || !record.Owners.Remove(owner) || record.Owners.Count > 0)
            return;
        Owned.Remove(key);
        Pending.Remove(key);
        try
        {
            record.Restore?.Invoke();
        }
        catch (Exception exception)
        {
            failures.Add(exception);
        }
    }

    private static bool OwnerAccepts(BlendKey key, Type valueType)
    {
        if (!Owned.TryGetValue(key, out var record) || record.ValueType == valueType)
            return true;
        ReportMismatch(key, record.ValueType, valueType);
        return false;
    }

    private static void ReportMismatch(BlendKey key, Type held, Type posted)
    {
        if (!ReportedMismatches.Add(key))
            return;
        var entity = new EntityRef(new Entity { Bits = key.EntityBits });
        _errorSink(
            $"timeline property '{key.PropertyPath}' on {entity} holds {held} values; "
                + $"a {posted} post to it was dropped"
        );
    }
}
