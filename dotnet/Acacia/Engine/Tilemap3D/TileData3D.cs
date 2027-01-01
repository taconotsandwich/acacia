using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Tilemap3D;

/// <summary>A sparse 3D tile grid, the cell data a
/// <see cref="TileData3DAsset"/> holds.</summary>
/// <remarks>
/// The grid a <see cref="Tilemap3D"/> edits, with the same rules: tiles live
/// inside <see cref="CellBounds"/>, every cell outside reads as empty, and
/// writing a tile outside grows the bounds to hold it. Tile ids use
/// <c>-1</c> for an empty cell and are not checked against a tileset: the
/// data names none. Backed by a native handle; release it with
/// <see cref="Dispose"/>. The asset byte codec is internal to the engine
/// and the editor, since building asset bytes is authoring; an editor
/// script saves the grid with <c>EditorAssets.WriteTileData3D</c>.
/// </remarks>
public sealed class TileData3D : IDisposable
{
    internal static readonly AsyncLocal<Func<byte[]?, ITileData3D>?> Query = new();
    private ITileData3D? _editorData;
    private bool _disposed;
    private ulong _handle;

    /// <summary>Creates empty tile data: empty cell bounds at the origin.</summary>
    /// <exception cref="InvalidOperationException">The native allocator returned no handle.</exception>
    public TileData3D()
    {
        if (Query.Value is { } factory)
            _editorData = factory(null);
        else
        {
            _handle = NativeMethods.acacia_tilemap3d_tile_data_new();
            if (_handle == 0)
                throw new InvalidOperationException(NativeErrors.Describe("Failed to allocate native TileData3D"));
        }
    }

    private TileData3D(ITileData3D data) => _editorData = data;

    private TileData3D(ulong handle)
    {
        if (handle == 0)
            throw new InvalidOperationException(NativeErrors.Describe("Failed to allocate native TileData3D"));
        _handle = handle;
    }

    /// <summary>Decodes <see cref="TileData3DAsset"/> bytes.</summary>
    /// <exception cref="InvalidDataException">The bytes are not a TileData3D payload.</exception>
    internal static unsafe TileData3D FromBytes(ReadOnlySpan<byte> bytes)
    {
        if (Query.Value is { } factory)
            return new TileData3D(factory(bytes.ToArray()));
        ulong handle;
        fixed (byte* ptr = bytes)
            handle = NativeMethods.acacia_tilemap3d_tile_data_decode((IntPtr)ptr, bytes.Length);
        if (handle == 0)
            throw new InvalidDataException(NativeErrors.Describe("Invalid TileData3D bytes"));
        return new TileData3D(handle);
    }

    /// <summary>Encodes the grid as <see cref="TileData3DAsset"/> bytes.</summary>
    internal unsafe byte[] ToBytes()
    {
        ThrowIfDisposed();
        if (_editorData is { } data)
            return data.ToBytes();
        int length;
        ThrowIfFailed(NativeMethods.acacia_tilemap3d_tile_data_encode(_handle, IntPtr.Zero, 0, (IntPtr)(&length)));
        byte[] bytes = new byte[length];
        fixed (byte* ptr = bytes)
            ThrowIfFailed(
                NativeMethods.acacia_tilemap3d_tile_data_encode(_handle, (IntPtr)ptr, bytes.Length, (IntPtr)(&length))
            );
        return bytes;
    }

    /// <summary>The box of cells that can hold a tile.</summary>
    /// <remarks>
    /// Writing a tile outside grows the bounds to hold it; clearing a cell
    /// never shrinks them.
    /// </remarks>
    public unsafe BoundsInt CellBounds
    {
        get
        {
            ThrowIfDisposed();
            if (_editorData is { } data)
                return data.CellBounds;
            int* bounds = stackalloc int[6];
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_tile_data_get_cell_bounds(_handle, (IntPtr)bounds));
            return CellValues.Bounds(bounds);
        }
    }

    /// <summary>How many cells hold a tile.</summary>
    public unsafe int UsedCellCount
    {
        get
        {
            ThrowIfDisposed();
            if (_editorData is { } data)
                return data.UsedCellCount;
            int count;
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_tile_data_get_used_cell_count(_handle, (IntPtr)(&count)));
            return count;
        }
    }

    /// <summary>The cell value, <see cref="TileCell3D.Empty"/> for an empty
    /// cell or one outside <see cref="CellBounds"/>.</summary>
    public unsafe TileCell3D GetTile(Vector3Int cell)
    {
        ThrowIfDisposed();
        if (_editorData is { } data)
            return data.GetTile(cell);
        int tile;
        byte orientation;
        ThrowIfFailed(
            NativeMethods.acacia_tilemap3d_tile_data_get_tile(
                _handle,
                cell.X,
                cell.Y,
                cell.Z,
                (IntPtr)(&tile),
                (IntPtr)(&orientation)
            )
        );
        return CellValues.Cell(tile, orientation);
    }

    /// <summary>Writes the tile id turned to <paramref name="orientation"/>
    /// at the cell; <c>-1</c> clears it.</summary>
    /// <remarks>
    /// A tile outside <see cref="CellBounds"/> grows the bounds to hold the
    /// cell; clearing a cell outside them does nothing.
    /// </remarks>
    public void SetTile(Vector3Int cell, int tileId, CellOrientation orientation = default)
    {
        CellValues.RequireTileId(tileId);
        ThrowIfDisposed();
        if (_editorData is { } data)
        {
            data.SetTile(cell, tileId, orientation);
            return;
        }
        ThrowIfBoundsFailed(
            NativeMethods.acacia_tilemap3d_tile_data_set_tile(
                _handle,
                cell.X,
                cell.Y,
                cell.Z,
                tileId,
                (byte)orientation.Index
            )
        );
    }

    /// <summary>Writes one tile id and orientation to every cell of
    /// <paramref name="area"/>; <c>-1</c> clears them.</summary>
    /// <remarks>A tile grows <see cref="CellBounds"/> to hold the box.</remarks>
    public void BoxFill(BoundsInt area, int tileId, CellOrientation orientation = default)
    {
        CellValues.RequireTileId(tileId);
        ThrowIfDisposed();
        if (_editorData is { } data)
        {
            data.BoxFill(area, tileId, orientation);
            return;
        }
        ThrowIfBoundsFailed(
            NativeMethods.acacia_tilemap3d_tile_data_box_fill(
                _handle,
                area.Position.X,
                area.Position.Y,
                area.Position.Z,
                area.Size.X,
                area.Size.Y,
                area.Size.Z,
                tileId,
                (byte)orientation.Index
            )
        );
    }

    /// <summary>Replaces <paramref name="results"/> with the cells that hold a tile.</summary>
    public unsafe int GetUsedCells(List<Vector3Int> results)
    {
        ArgumentNullException.ThrowIfNull(results);
        ThrowIfDisposed();
        if (_editorData is { } data)
        {
            data.GetUsedCells(results);
            return results.Count;
        }
        int count;
        ThrowIfFailed(
            NativeMethods.acacia_tilemap3d_tile_data_get_used_cells(_handle, IntPtr.Zero, 0, (IntPtr)(&count))
        );
        int[] cells = new int[count * 3];
        fixed (int* ptr = cells)
            ThrowIfFailed(
                NativeMethods.acacia_tilemap3d_tile_data_get_used_cells(_handle, (IntPtr)ptr, count, (IntPtr)(&count))
            );
        return CellValues.Fill(results, cells, count);
    }

    /// <summary>Sets the cell bounds, keeping the tiles inside both the old
    /// and the new bounds and dropping the rest.</summary>
    public void ResizeBounds(BoundsInt bounds)
    {
        ThrowIfDisposed();
        if (_editorData is { } data)
        {
            data.ResizeBounds(bounds);
            return;
        }
        ThrowIfFailed(
            NativeMethods.acacia_tilemap3d_tile_data_resize_bounds(
                _handle,
                bounds.Position.X,
                bounds.Position.Y,
                bounds.Position.Z,
                bounds.Size.X,
                bounds.Size.Y,
                bounds.Size.Z
            )
        );
    }

    /// <summary>Shrinks <see cref="CellBounds"/> to the smallest box that
    /// holds every tile, or to <c>default</c> (the empty box at the origin)
    /// when no cell holds one.</summary>
    public void CompressBounds()
    {
        ThrowIfDisposed();
        if (_editorData is { } data)
        {
            data.CompressBounds();
            return;
        }
        ThrowIfFailed(NativeMethods.acacia_tilemap3d_tile_data_compress_bounds(_handle));
    }

    /// <summary>Casts a ray in the grid's local space, for cells of
    /// <paramref name="cellSize"/>, and finds the first cell that holds a
    /// tile no further than <paramref name="maxDistance"/>.</summary>
    /// <remarks>A zero direction, or a cell size with a component that is
    /// not above zero, misses.</remarks>
    /// <exception cref="ArgumentOutOfRangeException">
    /// The origin, direction or cell size is not finite, or
    /// <paramref name="maxDistance"/> is NaN or negative.
    /// </exception>
    public unsafe bool Raycast(
        Vector3 localOrigin,
        Vector3 localDirection,
        Vector3 cellSize,
        float maxDistance,
        out CellHit hit
    )
    {
        CellValues.RequireRay(localOrigin, localDirection, maxDistance);
        RuntimeReferenceGuards.RequireFinite(cellSize, nameof(cellSize));
        ThrowIfDisposed();
        if (_editorData is { } data)
            return data.Raycast(localOrigin, localDirection, cellSize, maxDistance, out hit);
        int* cell = stackalloc int[3];
        int* normal = stackalloc int[3];
        float distance;
        int tile;
        byte orientation;
        byte found;
        ThrowIfFailed(
            NativeMethods.acacia_tilemap3d_tile_data_raycast(
                _handle,
                CellValues.Ffi(localOrigin),
                CellValues.Ffi(localDirection),
                CellValues.Ffi(cellSize),
                maxDistance,
                (IntPtr)cell,
                (IntPtr)normal,
                (IntPtr)(&distance),
                (IntPtr)(&tile),
                (IntPtr)(&orientation),
                (IntPtr)(&found)
            )
        );
        hit = found != 0 ? CellValues.Hit(cell, normal, distance, tile, orientation) : default;
        return found != 0;
    }

    /// <summary>Releases the native handle.</summary>
    public void Dispose()
    {
        _disposed = true;
        _editorData = null;
        if (_handle != 0)
        {
            NativeMethods.acacia_tilemap3d_tile_data_dispose(_handle);
            _handle = 0;
        }
        GC.SuppressFinalize(this);
    }

    ~TileData3D()
    {
        if (_handle != 0)
        {
            NativeMethods.acacia_tilemap3d_tile_data_dispose(_handle);
            _handle = 0;
        }
    }

    private void ThrowIfDisposed()
    {
        if (_disposed || (_handle == 0 && _editorData is null))
            throw new ObjectDisposedException(nameof(TileData3D));
    }

    private static void ThrowIfBoundsFailed(StatusCode status) =>
        TilemapBoundsException3D.ThrowIfFailed(status, "Native TileData3D call failed");

    private static void ThrowIfFailed(StatusCode status) =>
        NativeErrors.ThrowIfFailed(status, "Native TileData3D call failed");
}
