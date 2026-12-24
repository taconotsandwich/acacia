using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Tilemap2D;

/// <summary>A tile grid, the cell data a <see cref="TileData2DAsset"/> holds.</summary>
/// <remarks>
/// The grid a <see cref="Tilemap2D"/> edits, with the same rules: tiles live
/// inside <see cref="CellBounds"/>, every cell outside reads as empty, and
/// writing a tile outside grows the bounds to hold it. Cells are
/// <see cref="TileCell2D"/> values whose tile ids are not checked against a
/// tileset: the data names none. Backed by a native handle; release it with
/// <see cref="Dispose"/>. The asset byte codec is internal to the engine
/// and the editor, since building asset bytes is authoring; an editor
/// script saves the grid with <c>EditorAssets.WriteTileData2D</c>.
/// </remarks>
public sealed class TileData2D : IDisposable
{
    private ulong _handle;

    /// <summary>Creates empty tile data: empty cell bounds at the origin.</summary>
    /// <exception cref="InvalidOperationException">The native allocator returned no handle.</exception>
    public TileData2D()
        : this(NativeMethods.acacia_tilemap2d_tile_data_new()) { }

    private TileData2D(ulong handle)
    {
        if (handle == 0)
            throw new InvalidOperationException("Failed to allocate native TileData2D.");
        _handle = handle;
    }

    /// <summary>Decodes <see cref="TileData2DAsset"/> bytes.</summary>
    /// <exception cref="InvalidDataException">The bytes are not a TileData2D payload.</exception>
    internal static unsafe TileData2D FromBytes(ReadOnlySpan<byte> bytes)
    {
        ulong handle;
        fixed (byte* ptr = bytes)
            handle = NativeMethods.acacia_tilemap2d_tile_data_decode((IntPtr)ptr, bytes.Length);
        if (handle == 0)
            throw new InvalidDataException(NativeErrors.Describe("Invalid TileData2D bytes"));
        return new TileData2D(handle);
    }

    /// <summary>Encodes the grid as <see cref="TileData2DAsset"/> bytes.</summary>
    internal unsafe byte[] ToBytes()
    {
        ThrowIfDisposed();
        int length;
        ThrowIfFailed(NativeMethods.acacia_tilemap2d_tile_data_encode(_handle, IntPtr.Zero, 0, (IntPtr)(&length)));
        byte[] bytes = new byte[length];
        fixed (byte* ptr = bytes)
            ThrowIfFailed(
                NativeMethods.acacia_tilemap2d_tile_data_encode(_handle, (IntPtr)ptr, bytes.Length, (IntPtr)(&length))
            );
        return bytes;
    }

    /// <summary>The rectangle of cells that can hold a tile.</summary>
    /// <remarks>
    /// Writing a tile outside grows the bounds to hold it; clearing a cell
    /// never shrinks them.
    /// </remarks>
    public unsafe RectInt CellBounds
    {
        get
        {
            ThrowIfDisposed();
            int* bounds = stackalloc int[4];
            ThrowIfFailed(
                NativeMethods.acacia_tilemap2d_tile_data_get_cell_bounds(
                    _handle,
                    (IntPtr)bounds,
                    (IntPtr)(bounds + 1),
                    (IntPtr)(bounds + 2),
                    (IntPtr)(bounds + 3)
                )
            );
            return new RectInt(new Vector2Int(bounds[0], bounds[1]), new Vector2Int(bounds[2], bounds[3]));
        }
    }

    /// <summary>Sets the cell bounds, keeping the tiles inside both the old
    /// and the new bounds and dropping the rest.</summary>
    public void ResizeBounds(RectInt bounds)
    {
        ThrowIfDisposed();
        ThrowIfFailed(
            NativeMethods.acacia_tilemap2d_tile_data_resize_bounds(
                _handle,
                bounds.Position.X,
                bounds.Position.Y,
                bounds.Size.X,
                bounds.Size.Y
            )
        );
    }

    /// <summary>Shrinks <see cref="CellBounds"/> to the smallest rectangle
    /// that holds every tile, or to <c>default</c> (the empty rectangle at
    /// the origin) when no cell holds one.</summary>
    public void CompressBounds()
    {
        ThrowIfDisposed();
        ThrowIfFailed(NativeMethods.acacia_tilemap2d_tile_data_compress_bounds(_handle));
    }

    /// <summary>The cell value, <see cref="TileCell2D.Empty"/> for an empty
    /// cell or one outside <see cref="CellBounds"/>.</summary>
    public unsafe TileCell2D GetTile(Vector2Int cell)
    {
        ThrowIfDisposed();
        int tile;
        byte flips;
        byte tint;
        ThrowIfFailed(
            NativeMethods.acacia_tilemap2d_tile_data_get_tile(
                _handle,
                cell.X,
                cell.Y,
                (IntPtr)(&tile),
                (IntPtr)(&flips),
                (IntPtr)(&tint)
            )
        );
        return TileCell2D.FromNative(tile, flips, tint);
    }

    /// <summary>Writes the tile, flips and tint included, at the cell;
    /// <see cref="TileCell2D.Empty"/> clears it.</summary>
    /// <remarks>
    /// A tile outside <see cref="CellBounds"/> grows the bounds to hold the
    /// cell; clearing a cell outside them does nothing.
    /// </remarks>
    public void SetTile(Vector2Int cell, TileCell2D tile)
    {
        ThrowIfDisposed();
        ThrowIfFailed(
            NativeMethods.acacia_tilemap2d_tile_data_set_tile(
                _handle,
                cell.X,
                cell.Y,
                tile.TileId,
                tile.Flips,
                tile.Tint
            )
        );
    }

    /// <summary>Releases the native handle.</summary>
    public void Dispose()
    {
        if (_handle != 0)
        {
            NativeMethods.acacia_tilemap2d_tile_data_dispose(_handle);
            _handle = 0;
        }
        GC.SuppressFinalize(this);
    }

    ~TileData2D()
    {
        if (_handle != 0)
        {
            NativeMethods.acacia_tilemap2d_tile_data_dispose(_handle);
            _handle = 0;
        }
    }

    private void ThrowIfDisposed()
    {
        if (_handle == 0)
            throw new ObjectDisposedException(nameof(TileData2D));
    }

    private static void ThrowIfFailed(StatusCode status) =>
        NativeErrors.ThrowIfFailed(status, "Native TileData2D call failed");
}
