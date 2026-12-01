using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Timeline;

/// <summary>Value representation written by a <see cref="TimelineUiPropertyClip{T}"/>.</summary>
public enum UiPropertyValueKind : byte
{
    Float = 0,
    Vector2 = 1,
    Vector3 = 2,
    Vector4 = 3,
    Color = 4,
}

internal interface IUiPropertyClip
{
    string ElementSelector { get; }
    ulong ElementSlot { get; }
    uint ElementGeneration { get; }
    string PropertyName { get; }
    UiPropertyValueKind ValueKind { get; }
    bool TryPostSample(
        TimelinePlayer owner,
        EntityRef canvas,
        ulong slot,
        uint generation,
        float localTime,
        float weight);
}

/// <summary>
/// Curve clip driving one UI style longhand or <c>material-&lt;name&gt;</c> parameter on a mounted element
/// inside a target <c>UICanvas</c> through the unified <c>Timeline</c> property layer.
/// </summary>
public sealed class TimelineUiPropertyClip<T> : TimelineClip, ITimelineCurveClip, IUiPropertyClip
{
    /// <summary>Target selector (for example <c>"#panel"</c> or authored <c>data-acacia-id</c>).</summary>
    public string ElementSelector { get; }

    /// <summary>Explicit element handle slot when constructed from a live handle, else 0.</summary>
    public ulong ElementSlot { get; }

    /// <summary>Explicit element handle generation when constructed from a live handle, else 0.</summary>
    public uint ElementGeneration { get; }

    /// <summary>Target CSS longhand name or <c>material-&lt;name&gt;</c> parameter.</summary>
    public string PropertyName { get; }

    /// <summary>Sampled curve evaluated in local clip time.</summary>
    public Curve<T> Curve { get; }

    /// <summary>Value kind matching <typeparamref name="T"/>.</summary>
    public UiPropertyValueKind ValueKind { get; }

    /// <summary>Construct a UI property clip targeting an authored selector or local id on the bound canvas.</summary>
    public TimelineUiPropertyClip(
        TimelineClipId id,
        float startTime,
        float duration,
        string elementSelector,
        string propertyName,
        Curve<T> curve)
        : base(id, startTime, duration)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(elementSelector);
        ArgumentException.ThrowIfNullOrWhiteSpace(propertyName);
        ArgumentNullException.ThrowIfNull(curve);
        ElementSelector = elementSelector;
        PropertyName = propertyName;
        Curve = curve;
        ValueKind = InferKind();
    }

    internal TimelineUiPropertyClip(
        TimelineClipId id,
        float startTime,
        float duration,
        ulong elementSlot,
        uint elementGeneration,
        string propertyName,
        Curve<T> curve)
        : base(id, startTime, duration)
    {
        if (elementSlot == 0 || elementGeneration == 0)
            throw new ArgumentException("A UI element target handle cannot be empty.", nameof(elementSlot));
        ArgumentException.ThrowIfNullOrWhiteSpace(propertyName);
        ArgumentNullException.ThrowIfNull(curve);
        ElementSelector = string.Empty;
        ElementSlot = elementSlot;
        ElementGeneration = elementGeneration;
        PropertyName = propertyName;
        Curve = curve;
        ValueKind = InferKind();
    }

    bool ITimelineCurveClip.IsDiscrete => false;

    bool ITimelineCurveClip.IsEmpty => Curve.Keys.Count == 0;

    CurveInterpolation ITimelineCurveClip.Interpolation => Curve.Interpolation;

    bool ITimelineCurveClip.TryPostDiscrete(
        TimelinePlayer owner, EntityRef entity, ITrackBinder binder, float localTime, float weight) => false;

    bool IUiPropertyClip.TryPostSample(
        TimelinePlayer owner,
        EntityRef canvas,
        ulong slot,
        uint generation,
        float localTime,
        float weight)
    {
        if (Curve.Keys.Count == 0 || weight <= 0f) return false;
        switch (Curve)
        {
            case Curve<float> fc:
                UiPropertyTimelineBlendPool.PostFloat(
                    owner, canvas, slot, generation, PropertyName, fc.Sample(localTime), weight);
                return true;
            case Curve<Vector2> v2c:
                UiPropertyTimelineBlendPool.PostVector2(
                    owner, canvas, slot, generation, PropertyName, v2c.Sample(localTime), weight);
                return true;
            case Curve<Vector3> v3c:
                UiPropertyTimelineBlendPool.PostVector3(
                    owner, canvas, slot, generation, PropertyName, v3c.Sample(localTime), weight);
                return true;
            case Curve<Vector4> v4c:
                UiPropertyTimelineBlendPool.PostVector4(
                    owner, canvas, slot, generation, PropertyName, v4c.Sample(localTime), weight);
                return true;
            case Curve<Color> cc:
                UiPropertyTimelineBlendPool.PostColor(
                    owner, canvas, slot, generation, PropertyName, cc.Sample(localTime), weight);
                return true;
            default:
                throw new InvalidOperationException(
                    $"Unsupported UI timeline clip value type '{typeof(T)}'.");
        }
    }

    private static UiPropertyValueKind InferKind()
    {
        if (typeof(T) == typeof(float)) return UiPropertyValueKind.Float;
        if (typeof(T) == typeof(Vector2)) return UiPropertyValueKind.Vector2;
        if (typeof(T) == typeof(Vector3)) return UiPropertyValueKind.Vector3;
        if (typeof(T) == typeof(Vector4)) return UiPropertyValueKind.Vector4;
        if (typeof(T) == typeof(Color)) return UiPropertyValueKind.Color;
        throw new NotSupportedException($"TimelineUiPropertyClip does not support value type '{typeof(T)}'.");
    }
}
