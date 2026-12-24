using System.Numerics;

namespace Acacia.Engine.Tilemap2D;

/// <summary>The value of one <see cref="Tilemap2D"/> or <see cref="TileData2D"/>
/// cell: a tileset tile id drawn with any of three flips and a tint, or
/// empty.</summary>
/// <remarks>
/// The flips are the ones Tiled stores, applied in its order:
/// <see cref="TransformPoint"/> flips diagonally first, then horizontally,
/// then vertically. An empty cell has no flips and no tint, so every empty
/// cell, the default value among them, equals <see cref="Empty"/>.
/// </remarks>
public readonly record struct TileCell2D
{
    private const byte FlipHorizontalBit = 1;
    private const byte FlipVerticalBit = 1 << 1;
    private const byte FlipDiagonalBit = 1 << 2;

    // An occupied flag beside the id, so the default value is the empty cell.
    private readonly bool _occupied;
    private readonly int _tileId;
    private readonly byte _tint;

    /// <summary>A cell holding <paramref name="tileId"/> with no flips, or
    /// the empty cell for <c>-1</c>.</summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="tileId"/> is below <c>-1</c>.</exception>
    public TileCell2D(int tileId)
        : this(tileId, false, false, false) { }

    private TileCell2D(int tileId, bool flipHorizontal, bool flipVertical, bool flipDiagonal)
    {
        if (tileId < -1)
            throw new ArgumentOutOfRangeException(
                nameof(tileId),
                tileId,
                "Tile id must be -1 (empty) or a tileset index."
            );
        if (tileId == -1 && (flipHorizontal || flipVertical || flipDiagonal))
            throw new ArgumentException("An empty cell has no flips.", nameof(tileId));
        _occupied = tileId >= 0;
        _tileId = _occupied ? tileId : 0;
        FlipHorizontal = flipHorizontal;
        FlipVertical = flipVertical;
        FlipDiagonal = flipDiagonal;
    }

    /// <summary>The empty cell: tile id <c>-1</c>, no flips.</summary>
    public static TileCell2D Empty => new(-1);

    /// <summary>A cell holding <paramref name="tileId"/> drawn with the
    /// given flips.</summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="tileId"/> is below <c>-1</c>.</exception>
    /// <exception cref="ArgumentException"><paramref name="tileId"/> is <c>-1</c>
    /// and a flip is set: an empty cell has no flips.</exception>
    public static TileCell2D Transformed(int tileId, bool flipHorizontal, bool flipVertical, bool flipDiagonal) =>
        new(tileId, flipHorizontal, flipVertical, flipDiagonal);

    /// <summary>The tileset tile id, or <c>-1</c> for an empty cell.</summary>
    public int TileId => _occupied ? _tileId : -1;

    /// <summary>Whether the tile is mirrored left to right.</summary>
    public bool FlipHorizontal { get; }

    /// <summary>Whether the tile is mirrored top to bottom.</summary>
    public bool FlipVertical { get; }

    /// <summary>Whether the tile's x and y are swapped, mirroring it across
    /// its diagonal.</summary>
    public bool FlipDiagonal { get; }

    /// <summary>Whether the cell holds no tile.</summary>
    public bool IsEmpty => !_occupied;

    /// <summary>The index of the <see cref="Tilemap2D.TintPalette"/> color
    /// the tile draws with. Index 0 is white, the untinted tile.</summary>
    /// <remarks>An empty cell holds no tile to tint: it reads 0, and a tint
    /// set on it leaves it <see cref="Empty"/>.</remarks>
    public byte Tint
    {
        get => _tint;
        init => _tint = _occupied ? value : (byte)0;
    }

    /// <summary>Where a point of the source tile lands once the cell's flips
    /// apply, in tile coordinates normalized to <c>[0, 1]</c>.</summary>
    public Vector2 TransformPoint(Vector2 point)
    {
        float x = point.X;
        float y = point.Y;
        if (FlipDiagonal)
            (x, y) = (y, x);
        if (FlipHorizontal)
            x = 1f - x;
        if (FlipVertical)
            y = 1f - y;
        return new Vector2(x, y);
    }

    /// <summary>The flips as the flip bits the native calls take.</summary>
    internal byte Flips =>
        (byte)(
            (FlipHorizontal ? FlipHorizontalBit : 0)
            | (FlipVertical ? FlipVerticalBit : 0)
            | (FlipDiagonal ? FlipDiagonalBit : 0)
        );

    /// <summary>The cell a native call returned as a tile id, flip bits and
    /// tint.</summary>
    internal static TileCell2D FromNative(int tileId, byte flips, byte tint) =>
        tileId < 0
            ? Empty
            : new(
                tileId,
                (flips & FlipHorizontalBit) != 0,
                (flips & FlipVerticalBit) != 0,
                (flips & FlipDiagonalBit) != 0
            )
            {
                Tint = tint,
            };
}
