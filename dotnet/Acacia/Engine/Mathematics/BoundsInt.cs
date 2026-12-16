namespace Acacia.Engine.Mathematics;

/// <summary>A box of integer cells: <see cref="Position"/> is its min cell and
/// <see cref="Size"/> its cell count on each axis, so <see cref="Max"/> is exclusive.</summary>
/// <remarks>
/// The 3D twin of <see cref="RectInt"/>, member for member. Every value is
/// representable: the size is never negative and <c>Position + Size</c>
/// never overflows <see cref="int"/>. A zero size on any axis is an empty
/// box that holds no cell; <c>default</c> is the empty box at the origin.
/// </remarks>
public readonly struct BoundsInt : IEquatable<BoundsInt>
{
    /// <summary>Min cell, the same as <see cref="Min"/>.</summary>
    public Vector3Int Position { get; }

    /// <summary>Cell count on each axis.</summary>
    public Vector3Int Size { get; }

    /// <summary>Creates a box from its min cell and size.</summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// A size component is negative, or <c>position + size</c> overflows <see cref="int"/>.
    /// </exception>
    public BoundsInt(Vector3Int position, Vector3Int size)
    {
        if (size.X < 0 || size.Y < 0 || size.Z < 0)
            throw new ArgumentOutOfRangeException(nameof(size), size, "Size components must not be negative.");
        if (
            (long)position.X + size.X > int.MaxValue
            || (long)position.Y + size.Y > int.MaxValue
            || (long)position.Z + size.Z > int.MaxValue
        )
            throw new ArgumentOutOfRangeException(nameof(size), size, $"{position} + size overflows int.");
        Position = position;
        Size = size;
    }

    /// <summary>Creates a box from its min cell and exclusive max corner.</summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="maxExclusive"/> lies below <paramref name="min"/> on an axis,
    /// or the size overflows <see cref="int"/>.
    /// </exception>
    public static BoundsInt FromMinMax(Vector3Int min, Vector3Int maxExclusive) =>
        TryFromMinMax(min, maxExclusive, out BoundsInt box)
            ? box
            : throw new ArgumentOutOfRangeException(nameof(maxExclusive), maxExclusive, $"Not a box from min {min}.");

    /// <summary>Min cell, the same as <see cref="Position"/>.</summary>
    public Vector3Int Min => Position;

    /// <summary>Exclusive max corner, <c>Position + Size</c>.</summary>
    public Vector3Int Max => Position + Size;

    /// <summary>Whether the box holds no cell (a zero size on any axis).</summary>
    public bool IsEmpty => Size.X == 0 || Size.Y == 0 || Size.Z == 0;

    /// <summary>Whether the box holds the cell.</summary>
    public bool Contains(Vector3Int cell)
    {
        Vector3Int max = Max;
        return cell.X >= Position.X
            && cell.Y >= Position.Y
            && cell.Z >= Position.Z
            && cell.X < max.X
            && cell.Y < max.Y
            && cell.Z < max.Z;
    }

    /// <summary>The smallest box holding this one and the cell.</summary>
    /// <remarks>An empty box grows to the single cell.</remarks>
    /// <exception cref="ArgumentOutOfRangeException">The result is not representable.</exception>
    public BoundsInt Encapsulate(Vector3Int cell)
    {
        if (cell.X == int.MaxValue || cell.Y == int.MaxValue || cell.Z == int.MaxValue)
            throw new ArgumentOutOfRangeException(
                nameof(cell),
                cell,
                "A cell at int.MaxValue has no exclusive max corner."
            );
        Vector3Int end = cell + Vector3Int.One;
        Vector3Int min = IsEmpty ? cell : Vector3Int.Min(Position, cell);
        Vector3Int max = IsEmpty ? end : Vector3Int.Max(Max, end);
        return TryFromMinMax(min, max, out BoundsInt box)
            ? box
            : throw new ArgumentOutOfRangeException(nameof(cell), cell, $"Growing {this} to the cell overflows int.");
    }

    /// <summary>The cells both boxes hold, or <c>default</c> (the empty box
    /// at the origin) when they share none.</summary>
    public BoundsInt Intersect(BoundsInt other)
    {
        Vector3Int min = Vector3Int.Max(Position, other.Position);
        Vector3Int max = Vector3Int.Min(Max, other.Max);
        if (min.X >= max.X || min.Y >= max.Y || min.Z >= max.Z)
            return default;
        return new BoundsInt(min, max - min);
    }

    /// <summary>Every cell in row-major order: x fastest, then y, then z.</summary>
    public IEnumerable<Vector3Int> AllPositionsWithin => EnumerateCells(Position, Max);

    private static IEnumerable<Vector3Int> EnumerateCells(Vector3Int min, Vector3Int max)
    {
        for (int z = min.Z; z < max.Z; z++)
        for (int y = min.Y; y < max.Y; y++)
        for (int x = min.X; x < max.X; x++)
            yield return new Vector3Int(x, y, z);
    }

    private static bool TryFromMinMax(Vector3Int min, Vector3Int max, out BoundsInt box)
    {
        long width = (long)max.X - min.X;
        long height = (long)max.Y - min.Y;
        long depth = (long)max.Z - min.Z;
        if (
            width < 0
            || height < 0
            || depth < 0
            || width > int.MaxValue
            || height > int.MaxValue
            || depth > int.MaxValue
        )
        {
            box = default;
            return false;
        }
        box = new BoundsInt(min, new Vector3Int((int)width, (int)height, (int)depth));
        return true;
    }

    public bool Equals(BoundsInt other) => Position == other.Position && Size == other.Size;

    public override bool Equals(object? obj) => obj is BoundsInt b && Equals(b);

    public override int GetHashCode() => HashCode.Combine(Position, Size);

    public static bool operator ==(BoundsInt a, BoundsInt b) => a.Equals(b);

    public static bool operator !=(BoundsInt a, BoundsInt b) => !a.Equals(b);

    public override string ToString() =>
        $"BoundsInt({Position.X}, {Position.Y}, {Position.Z}, {Size.X}, {Size.Y}, {Size.Z})";
}
