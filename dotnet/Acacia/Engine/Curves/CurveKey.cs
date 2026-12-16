#nullable enable

namespace Acacia.Engine.Curves;

/// <summary>One keyframe in a <see cref="Curve{T}"/>.</summary>
public readonly struct CurveKey<T> : IEquatable<CurveKey<T>>
{
    public float Time { get; }
    public T Value { get; }
    public T? InTangent { get; }
    public T? OutTangent { get; }
    public bool HasInTangent { get; }
    public bool HasOutTangent { get; }
    public Ease? Ease { get; }

    public CurveKey(float time, T value)
    {
        Time = time;
        Value = value;
        InTangent = default;
        OutTangent = default;
        HasInTangent = false;
        HasOutTangent = false;
        Ease = null;
    }

    public CurveKey(float time, T value, Ease ease)
    {
        Time = time;
        Value = value;
        InTangent = default;
        OutTangent = default;
        HasInTangent = false;
        HasOutTangent = false;
        Ease = ease;
    }

    public CurveKey(float time, T value, T inTangent, T outTangent)
    {
        Time = time;
        Value = value;
        InTangent = inTangent;
        OutTangent = outTangent;
        HasInTangent = true;
        HasOutTangent = true;
        Ease = null;
    }

    public static CurveKey<T> Hermite(float time, T value, T inTangent, T outTangent) =>
        new(time, value, inTangent, outTangent);

    public bool Equals(CurveKey<T> other) =>
        Time.Equals(other.Time)
        && EqualityComparer<T>.Default.Equals(Value, other.Value)
        && HasInTangent == other.HasInTangent
        && HasOutTangent == other.HasOutTangent
        && (!HasInTangent || EqualityComparer<T>.Default.Equals(InTangent, other.InTangent))
        && (!HasOutTangent || EqualityComparer<T>.Default.Equals(OutTangent, other.OutTangent))
        && Ease == other.Ease;

    public override bool Equals(object? obj) => obj is CurveKey<T> other && Equals(other);

    public override int GetHashCode() =>
        HashCode.Combine(Time, Value, HasInTangent, InTangent, HasOutTangent, OutTangent, Ease);

    public static bool operator ==(CurveKey<T> left, CurveKey<T> right) => left.Equals(right);

    public static bool operator !=(CurveKey<T> left, CurveKey<T> right) => !left.Equals(right);
}
