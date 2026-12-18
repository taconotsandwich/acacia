#nullable enable

using System.Numerics;
using Acacia.Engine.Zones;

namespace Acacia.Engine.Zones;

/// <summary>The immutable geometric region covered by a <see cref="Zone2D"/>.</summary>
public abstract class ZoneShape2D : IEquatable<ZoneShape2D>
{
    private ZoneShape2D() { }

    /// <summary>Covers everywhere in 2D space without a transform.</summary>
    public sealed class Global : ZoneShape2D
    {
        public override bool Equals(ZoneShape2D? other) => other is Global;

        public override int GetHashCode() => typeof(Global).GetHashCode();
    }

    /// <summary>Axis-aligned rectangle with full edge lengths <see cref="Size"/>.</summary>
    public sealed class Rect(Vector2 size) : ZoneShape2D
    {
        public Vector2 Size { get; } = size;

        public void Deconstruct(out Vector2 size) => size = Size;

        public override bool Equals(ZoneShape2D? other) => other is Rect r && Size.Equals(r.Size);

        public override int GetHashCode() => HashCode.Combine(typeof(Rect), Size);
    }

    /// <summary>Circle of radius <see cref="Radius"/> centered at the node's origin.</summary>
    public sealed class Circle(float radius) : ZoneShape2D
    {
        public float Radius { get; } = radius;

        public void Deconstruct(out float radius) => radius = Radius;

        public override bool Equals(ZoneShape2D? other) => other is Circle c && Radius.Equals(c.Radius);

        public override int GetHashCode() => HashCode.Combine(typeof(Circle), Radius);
    }

    /// <summary>Y-aligned stadium with round caps and center segment [-HalfHeight, +HalfHeight].</summary>
    public sealed class Capsule(float radius, float halfHeight) : ZoneShape2D
    {
        public float Radius { get; } = radius;
        public float HalfHeight { get; } = halfHeight;

        public void Deconstruct(out float radius, out float halfHeight)
        {
            radius = Radius;
            halfHeight = HalfHeight;
        }

        public override bool Equals(ZoneShape2D? other) =>
            other is Capsule c && Radius.Equals(c.Radius) && HalfHeight.Equals(c.HalfHeight);

        public override int GetHashCode() => HashCode.Combine(typeof(Capsule), Radius, HalfHeight);
    }

    /// <summary>Simple closed 2D polygon defined by inline copied vertices.</summary>
    public sealed class Polygon : ZoneShape2D
    {
        private readonly Vector2[] _points;

        /// <summary>Ordered boundary vertices (implicit closing edge; concavity supported).</summary>
        public IReadOnlyList<Vector2> Points { get; }

        public Polygon(IEnumerable<Vector2> points)
        {
            ArgumentNullException.ThrowIfNull(points);
            _points = points as Vector2[] is { } array ? (Vector2[])array.Clone() : points.ToArray();
            Points = Array.AsReadOnly(_points);
        }

        internal ReadOnlySpan<Vector2> PointSpan => _points;

        public void Deconstruct(out IReadOnlyList<Vector2> points) => points = Points;

        public override bool Equals(ZoneShape2D? other) =>
            other is Polygon p && _points.AsSpan().SequenceEqual(p._points);

        public override int GetHashCode()
        {
            var hash = new HashCode();
            hash.Add(typeof(Polygon));
            foreach (Vector2 point in _points)
                hash.Add(point);
            return hash.ToHashCode();
        }
    }

    public abstract bool Equals(ZoneShape2D? other);

    public sealed override bool Equals(object? obj) => obj is ZoneShape2D other && Equals(other);

    public abstract override int GetHashCode();

    public static bool operator ==(ZoneShape2D? left, ZoneShape2D? right) => Equals(left, right);

    public static bool operator !=(ZoneShape2D? left, ZoneShape2D? right) => !Equals(left, right);

    /// <summary>Return an independent copy owning its own copied point array.</summary>
    public ZoneShape2D Clone() =>
        this switch
        {
            Global => new Global(),
            Rect rect => new Rect(rect.Size),
            Circle circle => new Circle(circle.Radius),
            Capsule capsule => new Capsule(capsule.Radius, capsule.HalfHeight),
            Polygon polygon => new Polygon(polygon.PointSpan.ToArray()),
            _ => throw new InvalidOperationException(),
        };

    /// <summary>Validate intrinsic authored dimensions and boundary geometry.</summary>
    public void Validate() => ZoneShapeValidation.Validate2D(this);
}
