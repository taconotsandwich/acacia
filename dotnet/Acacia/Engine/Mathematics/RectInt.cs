namespace Acacia.Engine.Mathematics;

/// <summary>A rectangle of integer cells: <see cref="Position"/> is its min cell and
/// <see cref="Size"/> its cell count on each axis, so <see cref="Max"/> is exclusive.</summary>
/// <remarks>
/// Every value is representable: the size is never negative and
/// <c>Position + Size</c> never overflows <see cref="int"/>. A zero size on
/// either axis is an empty rectangle that holds no cell; <c>default</c> is
/// the empty rectangle at the origin.
/// </remarks>
public readonly struct RectInt : IEquatable<RectInt>
{
    /// <summary>Min cell, the same as <see cref="Min"/>.</summary>
    public Vector2Int Position { get; }

    /// <summary>Cell count on each axis.</summary>
    public Vector2Int Size { get; }

    /// <summary>Creates a rectangle from its min cell and size.</summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// A size component is negative, or <c>position + size</c> overflows <see cref="int"/>.
    /// </exception>
    public RectInt(Vector2Int position, Vector2Int size)
    {
        if (size.X < 0 || size.Y < 0)
            throw new ArgumentOutOfRangeException(nameof(size), size, "Size components must not be negative.");
        if ((long)position.X + size.X > int.MaxValue || (long)position.Y + size.Y > int.MaxValue)
            throw new ArgumentOutOfRangeException(nameof(size), size, $"{position} + size overflows int.");
        Position = position;
        Size = size;
    }

    /// <summary>Creates a rectangle from its min cell and exclusive max corner.</summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="maxExclusive"/> lies below <paramref name="min"/> on an axis,
    /// or the size overflows <see cref="int"/>.
    /// </exception>
    public static RectInt FromMinMax(Vector2Int min, Vector2Int maxExclusive) =>
        TryFromMinMax(min, maxExclusive, out RectInt rect)
            ? rect
            : throw new ArgumentOutOfRangeException(
                nameof(maxExclusive),
                maxExclusive,
                $"Not a rectangle from min {min}."
            );

    /// <summary>Min cell, the same as <see cref="Position"/>.</summary>
    public Vector2Int Min => Position;

    /// <summary>Exclusive max corner, <c>Position + Size</c>.</summary>
    public Vector2Int Max => Position + Size;

    /// <summary>Whether the rectangle holds no cell (a zero size on either axis).</summary>
    public bool IsEmpty => Size.X == 0 || Size.Y == 0;

    /// <summary>Whether the rectangle holds the cell.</summary>
    public bool Contains(Vector2Int cell)
    {
        Vector2Int max = Max;
        return cell.X >= Position.X && cell.Y >= Position.Y && cell.X < max.X && cell.Y < max.Y;
    }

    /// <summary>The smallest rectangle holding this one and the cell.</summary>
    /// <remarks>An empty rectangle grows to the single cell.</remarks>
    /// <exception cref="ArgumentOutOfRangeException">The result is not representable.</exception>
    public RectInt Encapsulate(Vector2Int cell)
    {
        if (cell.X == int.MaxValue || cell.Y == int.MaxValue)
            throw new ArgumentOutOfRangeException(
                nameof(cell),
                cell,
                "A cell at int.MaxValue has no exclusive max corner."
            );
        Vector2Int end = new(cell.X + 1, cell.Y + 1);
        Vector2Int min = IsEmpty ? cell : new(Math.Min(Position.X, cell.X), Math.Min(Position.Y, cell.Y));
        Vector2Int max = IsEmpty ? end : new(Math.Max(Max.X, end.X), Math.Max(Max.Y, end.Y));
        return TryFromMinMax(min, max, out RectInt rect)
            ? rect
            : throw new ArgumentOutOfRangeException(nameof(cell), cell, $"Growing {this} to the cell overflows int.");
    }

    /// <summary>The cells both rectangles hold, or <c>default</c> (the empty
    /// rectangle at the origin) when they share none.</summary>
    public RectInt Intersect(RectInt other)
    {
        Vector2Int max = Max;
        Vector2Int otherMax = other.Max;
        int minX = Math.Max(Position.X, other.Position.X);
        int minY = Math.Max(Position.Y, other.Position.Y);
        int maxX = Math.Min(max.X, otherMax.X);
        int maxY = Math.Min(max.Y, otherMax.Y);
        if (minX >= maxX || minY >= maxY)
            return default;
        return new RectInt(new Vector2Int(minX, minY), new Vector2Int(maxX - minX, maxY - minY));
    }

    /// <summary>Every cell in row-major order: x fastest, then y.</summary>
    public IEnumerable<Vector2Int> AllPositionsWithin => EnumerateCells(Position, Max);

    private static IEnumerable<Vector2Int> EnumerateCells(Vector2Int min, Vector2Int max)
    {
        for (int y = min.Y; y < max.Y; y++)
        for (int x = min.X; x < max.X; x++)
            yield return new Vector2Int(x, y);
    }

    private static bool TryFromMinMax(Vector2Int min, Vector2Int max, out RectInt rect)
    {
        long width = (long)max.X - min.X;
        long height = (long)max.Y - min.Y;
        if (width < 0 || height < 0 || width > int.MaxValue || height > int.MaxValue)
        {
            rect = default;
            return false;
        }
        rect = new RectInt(min, new Vector2Int((int)width, (int)height));
        return true;
    }

    public bool Equals(RectInt other) => Position == other.Position && Size == other.Size;

    public override bool Equals(object? obj) => obj is RectInt r && Equals(r);

    public override int GetHashCode() => HashCode.Combine(Position, Size);

    public static bool operator ==(RectInt a, RectInt b) => a.Equals(b);

    public static bool operator !=(RectInt a, RectInt b) => !a.Equals(b);

    public override string ToString() => $"RectInt({Position.X}, {Position.Y}, {Size.X}, {Size.Y})";
}
