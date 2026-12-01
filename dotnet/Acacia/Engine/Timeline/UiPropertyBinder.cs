using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Timeline;

internal interface IUiPropertyTimelinePort
{
    bool TryResolveElement(EntityRef canvas, string selector, out ulong slot, out uint generation);

    void SetTimelineOverride(EntityRef canvas, ulong slot, uint generation, string propertyName, bool active);

    void WriteLayerValue(
        EntityRef canvas,
        ulong slot,
        uint generation,
        string propertyName,
        UiPropertyValueKind kind,
        float x,
        float y,
        float z,
        float w);
}

internal static partial class UiPropertyTimelinePort
{
    private static IUiPropertyTimelinePort? _registered;
    private static IUiPropertyTimelinePort? _testOverride;

    static UiPropertyTimelinePort() => RegisterBuiltInPort();

    static partial void RegisterBuiltInPort();

    internal static void Register(IUiPropertyTimelinePort port) => _registered = port;

    internal static void SetForTests(IUiPropertyTimelinePort? port) => _testOverride = port;

    internal static IUiPropertyTimelinePort Current =>
        _testOverride ?? _registered
        ?? throw new InvalidOperationException(
            "UI timeline binder requires the acacia-ui engine package or a test port.");
}

internal readonly record struct UiPropertyTargetKey(
    ulong CanvasBits,
    ulong ElementSlot,
    uint ElementGeneration,
    string PropertyName);

internal static class UiPropertyTimelineBlendPool
{
    private sealed class ClaimRecord
    {
        public readonly HashSet<object> Owners = new(ReferenceEqualityComparer.Instance);
    }

    private interface IAccumulator
    {
        UiPropertyValueKind Kind { get; }
        void Flush(UiPropertyTargetKey key);
    }

    private sealed class FloatAcc : IAccumulator
    {
        public UiPropertyValueKind Kind => UiPropertyValueKind.Float;
        public float Sum;
        public float Weight;

        public void Flush(UiPropertyTargetKey key)
        {
            if (Weight <= 0f) return;
            UiPropertyTimelinePort.Current.WriteLayerValue(
                new EntityRef(new Entity { Bits = key.CanvasBits }),
                key.ElementSlot,
                key.ElementGeneration,
                key.PropertyName,
                UiPropertyValueKind.Float,
                Sum / Weight,
                0f,
                0f,
                0f);
        }
    }

    private sealed class VectorAcc(UiPropertyValueKind kind) : IAccumulator
    {
        public UiPropertyValueKind Kind => kind;
        public Vector4 Sum;
        public float Weight;

        public void Flush(UiPropertyTargetKey key)
        {
            if (Weight <= 0f) return;
            Vector4 avg = Sum / Weight;
            UiPropertyTimelinePort.Current.WriteLayerValue(
                new EntityRef(new Entity { Bits = key.CanvasBits }),
                key.ElementSlot,
                key.ElementGeneration,
                key.PropertyName,
                kind,
                avg.X,
                avg.Y,
                avg.Z,
                avg.W);
        }
    }

    private sealed class ColorAcc : IAccumulator
    {
        public UiPropertyValueKind Kind => UiPropertyValueKind.Color;
        public Vector4 LinearSum;
        public float Weight;

        public void Flush(UiPropertyTargetKey key)
        {
            if (Weight <= 0f) return;
            Color encoded = Color.FromLinear(LinearSum / Weight);
            UiPropertyTimelinePort.Current.WriteLayerValue(
                new EntityRef(new Entity { Bits = key.CanvasBits }),
                key.ElementSlot,
                key.ElementGeneration,
                key.PropertyName,
                UiPropertyValueKind.Color,
                encoded.R,
                encoded.G,
                encoded.B,
                encoded.A);
        }
    }

    private static readonly Dictionary<UiPropertyTargetKey, ClaimRecord> Claims = new();
    private static readonly Dictionary<UiPropertyTargetKey, IAccumulator> Pending = new();

    internal static UiPropertyTargetKey AcquireClaim(
        object claimToken,
        EntityRef canvas,
        ulong slot,
        uint generation,
        string propertyName)
    {
        var key = new UiPropertyTargetKey(canvas.Inner.Bits, slot, generation, propertyName);
        if (!Claims.TryGetValue(key, out var record))
        {
            record = new ClaimRecord();
            Claims[key] = record;
            UiPropertyTimelinePort.Current.SetTimelineOverride(canvas, slot, generation, propertyName, true);
        }
        record.Owners.Add(claimToken);
        return key;
    }

    internal static void ReleaseClaim(object claimToken, UiPropertyTargetKey key)
    {
        if (!Claims.TryGetValue(key, out var record) || !record.Owners.Remove(claimToken) || record.Owners.Count > 0)
            return;
        Claims.Remove(key);
        Pending.Remove(key);
        UiPropertyTimelinePort.Current.SetTimelineOverride(
            new EntityRef(new Entity { Bits = key.CanvasBits }),
            key.ElementSlot,
            key.ElementGeneration,
            key.PropertyName,
            false);
    }

    internal static void PostFloat(
        TimelinePlayer owner, EntityRef canvas, ulong slot, uint generation, string property, float value, float weight)
    {
        if (weight <= 0f) return;
        var key = new UiPropertyTargetKey(canvas.Inner.Bits, slot, generation, property);
        if (!Pending.TryGetValue(key, out var existing))
        {
            var acc = new FloatAcc { Sum = value * weight, Weight = weight };
            Pending[key] = acc;
            return;
        }
        if (existing is FloatAcc floatAcc)
        {
            floatAcc.Sum += value * weight;
            floatAcc.Weight += weight;
        }
    }

    internal static void PostVector2(
        TimelinePlayer owner,
        EntityRef canvas,
        ulong slot,
        uint generation,
        string property, Vector2 value, float weight)
    {
        if (weight <= 0f) return;
        PostVector(canvas, slot, generation, property, UiPropertyValueKind.Vector2, new Vector4(value, 0f, 0f), weight);
    }

    internal static void PostVector3(
        TimelinePlayer owner,
        EntityRef canvas,
        ulong slot,
        uint generation,
        string property, Vector3 value, float weight)
    {
        if (weight <= 0f) return;
        PostVector(canvas, slot, generation, property, UiPropertyValueKind.Vector3, new Vector4(value, 0f), weight);
    }

    internal static void PostVector4(
        TimelinePlayer owner,
        EntityRef canvas,
        ulong slot,
        uint generation,
        string property, Vector4 value, float weight)
    {
        if (weight <= 0f) return;
        PostVector(canvas, slot, generation, property, UiPropertyValueKind.Vector4, value, weight);
    }

    private static void PostVector(
        EntityRef canvas,
        ulong slot,
        uint generation,
        string property,
        UiPropertyValueKind kind,
        Vector4 value,
        float weight)
    {
        var key = new UiPropertyTargetKey(canvas.Inner.Bits, slot, generation, property);
        if (!Pending.TryGetValue(key, out var existing))
        {
            Pending[key] = new VectorAcc(kind) { Sum = value * weight, Weight = weight };
            return;
        }
        if (existing is VectorAcc vecAcc && vecAcc.Kind == kind)
        {
            vecAcc.Sum += value * weight;
            vecAcc.Weight += weight;
        }
    }

    internal static void PostColor(
        TimelinePlayer owner, EntityRef canvas, ulong slot, uint generation, string property, Color value, float weight)
    {
        if (weight <= 0f) return;
        var key = new UiPropertyTargetKey(canvas.Inner.Bits, slot, generation, property);
        if (!Pending.TryGetValue(key, out var existing))
        {
            Pending[key] = new ColorAcc { LinearSum = value.ToLinear() * weight, Weight = weight };
            return;
        }
        if (existing is ColorAcc colorAcc)
        {
            colorAcc.LinearSum += value.ToLinear() * weight;
            colorAcc.Weight += weight;
        }
    }

    internal static void Flush(ref CallbackFailures failures)
    {
        if (Pending.Count == 0) return;
        foreach (var (key, entry) in Pending)
        {
            try
            {
                entry.Flush(key);
            }
            catch (Exception exception)
            {
                failures.Add(exception);
            }
        }
        Pending.Clear();
    }

    internal static void ResetForTests()
    {
        Pending.Clear();
        Claims.Clear();
    }
}

/// <summary>
/// Built-in binder for <see cref="BuiltinTrackTypeId.UiProperty"/> tracks. Acquires and releases
/// <c>UiPropertyWriteLayer.Timeline</c> overrides across active clip lifetimes and blends overlapping values.
/// </summary>
public sealed class UiPropertyBinder : ITimelineContextTrackBinder, ITimelineCheckpointBinder
{
    private sealed class ActiveClipClaim
    {
        public UiPropertyTargetKey Target;
    }

    private readonly Dictionary<TimelineClipId, ActiveClipClaim> _activeClaims = new();

    public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime)
    {
        if (clip is not IUiPropertyClip)
            throw new ArgumentException("UiPropertyBinder requires a TimelineUiPropertyClip.", nameof(clip));
    }

    public void Evaluate(
        TimelineEvaluationContext context,
        TimelineClip clip,
        float localTime,
        float normalizedTime)
    {
        if (clip is not IUiPropertyClip uiClip)
            throw new ArgumentException("UiPropertyBinder requires a TimelineUiPropertyClip.", nameof(clip));

        var canvas = RequireCanvasEntity(context);
        var claim = EnsureClaim(canvas, clip.Id, uiClip);
        if (claim is null) return;

        float weight = TimelineSampler.ClipBlendWeight(clip, context.TimelineTime) * context.Player.Weight;
        if (weight <= 0f) return;
        uiClip.TryPostSample(
            context.Player, canvas, claim.Target.ElementSlot, claim.Target.ElementGeneration, localTime, weight);
    }

    public void OnClipEnter(TimelineEvaluationContext context, TimelineClip clip)
    {
        if (clip is not IUiPropertyClip uiClip)
            throw new ArgumentException("UiPropertyBinder requires a TimelineUiPropertyClip.", nameof(clip));
        var canvas = RequireCanvasEntity(context);
        _ = EnsureClaim(canvas, clip.Id, uiClip);
    }

    public void OnClipExit(TimelineEvaluationContext context, TimelineClip clip)
    {
        if (clip is not IUiPropertyClip)
            throw new ArgumentException("UiPropertyBinder requires a TimelineUiPropertyClip.", nameof(clip));
        if (_activeClaims.Remove(clip.Id, out var claim))
            UiPropertyTimelineBlendPool.ReleaseClaim(claim, claim.Target);
    }

    public ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context)
    {
        var snapshot = _activeClaims.ToDictionary(pair => pair.Key, pair => pair.Value.Target);
        return new Checkpoint(this, snapshot);
    }

    private ActiveClipClaim? EnsureClaim(EntityRef canvas, TimelineClipId clipId, IUiPropertyClip clip)
    {
        if (_activeClaims.TryGetValue(clipId, out var existing) && existing.Target.CanvasBits == canvas.Inner.Bits)
            return existing;

        ulong slot = clip.ElementSlot;
        uint generation = clip.ElementGeneration;
        if (slot == 0 || generation == 0)
        {
            if (!UiPropertyTimelinePort.Current.TryResolveElement(
                canvas, clip.ElementSelector, out slot, out generation))
                return null;
        }
        var claim = new ActiveClipClaim();
        claim.Target = UiPropertyTimelineBlendPool.AcquireClaim(claim, canvas, slot, generation, clip.PropertyName);
        _activeClaims[clipId] = claim;
        return claim;
    }

    private static EntityRef RequireCanvasEntity(TimelineEvaluationContext context)
    {
        if (!context.Bindings.TryGetEntity(context.Track.BindingId, out var canvas) || canvas.Inner.Bits == 0)
            throw new InvalidOperationException(
                $"UI timeline track '{context.Track.Id}' binding '{context.Track.BindingId}' is missing.");
        return canvas;
    }

    private sealed class Checkpoint(
        UiPropertyBinder binder,
        Dictionary<TimelineClipId, UiPropertyTargetKey> snapshot) : ITimelineTrackCheckpoint
    {
        public void Validate(TimelineEvaluationContext context) { }

        public void Restore(TimelineEvaluationContext context)
        {
            foreach (var claim in binder._activeClaims.Values)
                UiPropertyTimelineBlendPool.ReleaseClaim(claim, claim.Target);
            binder._activeClaims.Clear();

            foreach (var (clipId, key) in snapshot)
            {
                var claim = new ActiveClipClaim();
                claim.Target = UiPropertyTimelineBlendPool.AcquireClaim(
                    claim,
                    new EntityRef(new Entity { Bits = key.CanvasBits }),
                    key.ElementSlot,
                    key.ElementGeneration,
                    key.PropertyName);
                binder._activeClaims[clipId] = claim;
            }
        }
    }
}
