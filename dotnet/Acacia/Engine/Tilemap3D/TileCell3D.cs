namespace Acacia.Engine.Tilemap3D;

/// <summary>The value of one <see cref="Tilemap3D"/> cell: a tileset tile id
/// turned to an orientation, or empty.</summary>
/// <remarks>An empty cell has no rotation, so every empty cell, the default
/// value among them, equals <see cref="Empty"/>.</remarks>
public readonly record struct TileCell3D
{
    // An occupied flag beside the id, so the default value is the empty cell.
    private readonly bool _occupied;
    private readonly int _tileId;

    /// <summary>A cell holding <paramref name="tileId"/> turned to
    /// <paramref name="orientation"/>, or the empty cell for <c>-1</c>.</summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="tileId"/> is below <c>-1</c>.</exception>
    /// <exception cref="ArgumentException"><paramref name="tileId"/> is <c>-1</c>
    /// and the orientation is not the identity: an empty cell has no rotation.</exception>
    public TileCell3D(int tileId, CellOrientation orientation = default)
    {
        CellValues.RequireTileId(tileId);
        if (tileId == -1 && orientation != CellOrientation.Identity)
            throw new ArgumentException("An empty cell has no rotation.", nameof(orientation));
        _occupied = tileId >= 0;
        _tileId = _occupied ? tileId : 0;
        Orientation = orientation;
    }

    /// <summary>The empty cell: tile id <c>-1</c>, no rotation.</summary>
    public static TileCell3D Empty => default;

    /// <summary>The tileset tile id, or <c>-1</c> for an empty cell.</summary>
    public int TileId => _occupied ? _tileId : -1;

    /// <summary>The rotation the tile is drawn and collides with.</summary>
    public CellOrientation Orientation { get; }

    /// <summary>Whether the cell holds no tile.</summary>
    public bool IsEmpty => !_occupied;
}
