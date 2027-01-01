#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Bake-time area override applied to walkable cells inside a volume.
/// Mirrors Rust's <c>BakeAreaModifier</c>.
/// </summary>
public readonly struct BakeAreaModifier : IEquatable<BakeAreaModifier>
{
    public NavAreaId Area { get; }
    public AreaModifierShape Shape { get; }
    public Vector3 Position { get; }
    public Quaternion Rotation { get; }

    public BakeAreaModifier(NavAreaId area, AreaModifierShape shape, Vector3 position, Quaternion rotation)
    {
        NavigationGuards.RequireFinite(position, nameof(position));
        NavigationGuards.RequireFiniteRotation(rotation, nameof(rotation));
        Area = area;
        Shape = shape;
        Position = position;
        Rotation = rotation;
    }

    public BakeAreaModifier(NavAreaId area, AreaModifierShape shape, Vector3 position)
        : this(area, shape, position, Quaternion.Identity) { }

    /// <summary>
    /// Construct an axis-aligned box area modifier covering <c>[min, max]</c>.
    /// </summary>
    public static BakeAreaModifier FromBounds(Vector3 min, Vector3 max, NavAreaId area)
    {
        NavigationGuards.RequireFinite(min, nameof(min));
        NavigationGuards.RequireFinite(max, nameof(max));
        Vector3 lo = Vector3.Min(min, max);
        Vector3 hi = Vector3.Max(min, max);
        Vector3 halfExtents = (hi - lo) * 0.5f;
        Vector3 center = (lo + hi) * 0.5f;
        return new BakeAreaModifier(area, AreaModifierShape.Box(halfExtents), center, Quaternion.Identity);
    }

    internal void Validate(string name) => NavigationGuards.RequireFiniteRotation(Rotation, name);

    public bool Equals(BakeAreaModifier other) =>
        Area == other.Area
        && Shape.Equals(other.Shape)
        && Position.Equals(other.Position)
        && Rotation.Equals(other.Rotation);

    public override bool Equals(object? obj) => obj is BakeAreaModifier other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Area, Shape, Position, Rotation);

    public static bool operator ==(BakeAreaModifier left, BakeAreaModifier right) => left.Equals(right);

    public static bool operator !=(BakeAreaModifier left, BakeAreaModifier right) => !left.Equals(right);
}
