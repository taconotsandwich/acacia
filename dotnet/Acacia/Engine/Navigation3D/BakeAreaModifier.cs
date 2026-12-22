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
    public Vector3 TransformPos { get; }
    public Quaternion TransformRot { get; }

    public BakeAreaModifier(NavAreaId area, AreaModifierShape shape, Vector3 transformPos, Quaternion transformRot)
    {
        NavigationGuards.RequireArea(area, nameof(area));
        shape.Validate(nameof(shape));
        NavigationGuards.RequireFinite(transformPos, nameof(transformPos));
        RequireFiniteRotation(transformRot, nameof(transformRot));
        Area = area;
        Shape = shape;
        TransformPos = transformPos;
        TransformRot = transformRot;
    }

    public BakeAreaModifier(NavAreaId area, AreaModifierShape shape, Vector3 transformPos)
        : this(area, shape, transformPos, Quaternion.Identity) { }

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

    internal void Validate(string name)
    {
        NavigationGuards.RequireArea(Area, name);
        Shape.Validate(name);
        NavigationGuards.RequireFinite(TransformPos, name);
        RequireFiniteRotation(TransformRot, name);
    }

    private static void RequireFiniteRotation(Quaternion rotation, string name)
    {
        if (
            !float.IsFinite(rotation.X)
            || !float.IsFinite(rotation.Y)
            || !float.IsFinite(rotation.Z)
            || !float.IsFinite(rotation.W)
            || rotation.LengthSquared() <= 0f
        )
        {
            throw new ArgumentOutOfRangeException(name, rotation, "Rotation must be a finite non-zero quaternion.");
        }
    }

    public bool Equals(BakeAreaModifier other) =>
        Area == other.Area
        && Shape.Equals(other.Shape)
        && TransformPos.Equals(other.TransformPos)
        && TransformRot.Equals(other.TransformRot);

    public override bool Equals(object? obj) => obj is BakeAreaModifier other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Area, Shape, TransformPos, TransformRot);

    public static bool operator ==(BakeAreaModifier left, BakeAreaModifier right) => left.Equals(right);

    public static bool operator !=(BakeAreaModifier left, BakeAreaModifier right) => !left.Equals(right);
}
