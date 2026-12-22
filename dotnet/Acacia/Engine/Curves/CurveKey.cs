#nullable enable

namespace Acacia.Engine.Curves;

/// <summary>One keyframe in a <see cref="Curve{T}"/>.</summary>
/// <remarks>
/// <see cref="InWeight"/> and <see cref="OutWeight"/> set how far the
/// <see cref="CurveInterpolation.CubicHermite"/> handles arriving at and leaving the key reach,
/// as a fraction in <c>[0, 1]</c> of the time span of the segment they shape. An unset weight
/// reaches a third of it, the plain Hermite handle.
/// </remarks>
public readonly struct CurveKey<T> : IEquatable<CurveKey<T>>
{
    public float Time { get; }
    public T Value { get; }
    public T? InTangent { get; }
    public T? OutTangent { get; }
    public bool HasInTangent { get; }
    public bool HasOutTangent { get; }
    public float? InWeight { get; init; }
    public float? OutWeight { get; init; }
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

    /// <summary>A key whose segment to the next key is reshaped by <paramref name="ease"/>.</summary>
    public static CurveKey<T> WithEase(float time, T value, Ease ease) => new(time, value, ease);

    public static CurveKey<T> Hermite(float time, T value, T inTangent, T outTangent) =>
        new(time, value, inTangent, outTangent);

    /// <summary>A Hermite key whose handles reach <paramref name="inWeight"/> and
    /// <paramref name="outWeight"/> of their segments.</summary>
    public static CurveKey<T> Weighted(
        float time,
        T value,
        T inTangent,
        T outTangent,
        float inWeight,
        float outWeight
    ) => new(time, value, inTangent, outTangent) { InWeight = inWeight, OutWeight = outWeight };

    public bool Equals(CurveKey<T> other) =>
        Time.Equals(other.Time)
        && EqualityComparer<T>.Default.Equals(Value, other.Value)
        && HasInTangent == other.HasInTangent
        && HasOutTangent == other.HasOutTangent
        && (!HasInTangent || EqualityComparer<T>.Default.Equals(InTangent, other.InTangent))
        && (!HasOutTangent || EqualityComparer<T>.Default.Equals(OutTangent, other.OutTangent))
        && InWeight.Equals(other.InWeight)
        && OutWeight.Equals(other.OutWeight)
        && Ease == other.Ease;

    public override bool Equals(object? obj) => obj is CurveKey<T> other && Equals(other);

    public override int GetHashCode()
    {
        var hash = new HashCode();
        hash.Add(Time);
        hash.Add(Value);
        hash.Add(HasInTangent);
        hash.Add(InTangent);
        hash.Add(HasOutTangent);
        hash.Add(OutTangent);
        hash.Add(InWeight);
        hash.Add(OutWeight);
        hash.Add(Ease);
        return hash.ToHashCode();
    }

    public static bool operator ==(CurveKey<T> left, CurveKey<T> right) => left.Equals(right);

    public static bool operator !=(CurveKey<T> left, CurveKey<T> right) => !left.Equals(right);
}
