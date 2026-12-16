#nullable enable

using System.Numerics;

namespace Acacia.Engine.Water;

/// <summary>The water surface over one point, as the last fixed step left it.</summary>
public readonly struct WaterSample : IEquatable<WaterSample>
{
    internal WaterSample(float height, Vector3 normal, float errorBound)
    {
        Height = height;
        Normal = normal;
        ErrorBound = errorBound;
    }

    /// <summary>World height of the surface, in metres.</summary>
    public float Height { get; }

    /// <summary>Unit normal of the surface, facing up out of the water.</summary>
    public Vector3 Normal { get; }

    /// <summary>
    /// How far the drawn surface can be from <see cref="Height"/>, in metres, at three
    /// standard deviations.
    /// </summary>
    public float ErrorBound { get; }

    /// <inheritdoc />
    public bool Equals(WaterSample other) =>
        Height.Equals(other.Height) && Normal.Equals(other.Normal) && ErrorBound.Equals(other.ErrorBound);

    /// <inheritdoc />
    public override bool Equals(object? obj) => obj is WaterSample other && Equals(other);

    /// <inheritdoc />
    public override int GetHashCode() => HashCode.Combine(Height, Normal, ErrorBound);

    public static bool operator ==(WaterSample left, WaterSample right) => left.Equals(right);

    public static bool operator !=(WaterSample left, WaterSample right) => !left.Equals(right);
}
