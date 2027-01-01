using System.Buffers;
using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tilemap;

namespace Acacia.Engine.Tilemap2D;

/// <summary>A 2D tile grid rendered from a shared tileset.</summary>
/// <remarks>
/// Cell reads and writes use <see cref="TileCell2D"/> values: a tile id with
/// its flips and tint, or <see cref="TileCell2D.Empty"/>. A tile's color is
/// its texel times its <see cref="TintPalette"/> color times
/// <see cref="Color"/>.
/// Tiles live inside <see cref="CellBounds"/>: every cell outside reads as
/// empty, and writing a tile outside grows the bounds to hold it.
/// Collision, property, and coordinate-conversion queries read the tilemap's
/// tileset asset (collision shapes, properties, and the tile size), so they
/// fail while it is still loading. Coordinate conversion uses the tilemap's
/// own transform origin, projection, and tile size — the same math the
/// renderer and the collider generator use, so picking always agrees with
/// what is drawn.
/// </remarks>
public sealed partial class Tilemap2D : Component2D
{
    internal Tilemap2D(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    /// <summary>Return the entity's native Tilemap2D wrapper, throwing if absent.</summary>
    public static Tilemap2D Of(Entity entity) =>
        ComponentRegistry.TryGet<Tilemap2D>(entity, out var tilemap)
            ? tilemap!
            : throw new InvalidOperationException("Entity does not have a Tilemap2D component.");

    /// <summary>The cells the tilemap stores tiles for.</summary>
    /// <remarks>
    /// <see cref="SetTile"/> grows the bounds to hold a tile written outside
    /// them; clearing a cell never shrinks them. During script dispatch this
    /// reads the committed bounds: growth from this script's pending writes
    /// lands when they flush.
    /// </remarks>
    public unsafe RectInt CellBounds
    {
        get
        {
            int* bounds = stackalloc int[4];
            ThrowIfFailed(
                NativeMethods.acacia_tilemap2d_get_cell_bounds(
                    Entity,
                    (IntPtr)bounds,
                    (IntPtr)(bounds + 1),
                    (IntPtr)(bounds + 2),
                    (IntPtr)(bounds + 3)
                )
            );
            return new RectInt(new Vector2Int(bounds[0], bounds[1]), new Vector2Int(bounds[2], bounds[3]));
        }
    }

    /// <summary>Set the cell bounds, keeping the tiles inside both the old
    /// and the new bounds and dropping the rest.</summary>
    /// <remarks>
    /// During script dispatch the resize lands with the script's other
    /// writes; a pending <see cref="SetTile"/> from the same dispatch still
    /// reads back through <see cref="GetTile"/> until then.
    /// </remarks>
    public void ResizeBounds(RectInt bounds) =>
        ThrowIfBoundsFailed(
            NativeMethods.acacia_tilemap2d_resize_bounds(
                Entity,
                bounds.Position.X,
                bounds.Position.Y,
                bounds.Size.X,
                bounds.Size.Y
            )
        );

    /// <summary>Shrink <see cref="CellBounds"/> to the smallest rectangle that
    /// holds every tile, or to <c>default</c> (the empty rectangle at the
    /// origin) when no cell holds one.</summary>
    /// <remarks>
    /// During script dispatch the compress lands with the script's other
    /// writes, after the ones made before it.
    /// </remarks>
    public void CompressBounds() => ThrowIfBoundsFailed(NativeMethods.acacia_tilemap2d_compress_bounds(Entity));

    /// <summary>World-space projection mode of the grid.</summary>
    /// <remarks>
    /// A set moves every cell: the tiles draw and wall colliders rebuild in
    /// the new layout. During script dispatch the set lands with the script's
    /// other writes, and this property reads it back until then; the
    /// coordinate conversions use the committed layout.
    /// </remarks>
    /// <exception cref="ArgumentOutOfRangeException">The value is not a defined projection.</exception>
    public unsafe TilemapProjection Projection
    {
        get
        {
            byte* projection = stackalloc byte[1];
            ThrowIfFailed(NativeMethods.acacia_tilemap2d_get_projection(Entity, (IntPtr)projection));
            return (TilemapProjection)(*projection);
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_tilemap2d_set_projection(Entity, (byte)value));
        }
    }

    /// <summary>The axis whose lines alternate in a
    /// <see cref="TilemapProjection.Staggered"/> or
    /// <see cref="TilemapProjection.Hexagonal"/> grid.</summary>
    /// <remarks>A set moves the cells as a <see cref="Projection"/> set does.</remarks>
    /// <exception cref="ArgumentOutOfRangeException">The value is not a defined axis.</exception>
    public unsafe TilemapStaggerAxis StaggerAxis
    {
        get
        {
            byte axis;
            ThrowIfFailed(NativeMethods.acacia_tilemap2d_get_stagger_axis(Entity, (IntPtr)(&axis)));
            return (TilemapStaggerAxis)axis;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_tilemap2d_set_stagger_axis(Entity, (byte)value));
        }
    }

    /// <summary>Which lines of a <see cref="TilemapProjection.Staggered"/> or
    /// <see cref="TilemapProjection.Hexagonal"/> grid shift.</summary>
    /// <remarks>A set moves the cells as a <see cref="Projection"/> set does.</remarks>
    /// <exception cref="ArgumentOutOfRangeException">The value is not a defined index.</exception>
    public unsafe TilemapStaggerIndex StaggerIndex
    {
        get
        {
            byte index;
            ThrowIfFailed(NativeMethods.acacia_tilemap2d_get_stagger_index(Entity, (IntPtr)(&index)));
            return (TilemapStaggerIndex)index;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_tilemap2d_set_stagger_index(Entity, (byte)value));
        }
    }

    /// <summary>The length in tileset pixels of a hexagon's flat side along
    /// the <see cref="StaggerAxis"/>.</summary>
    /// <remarks>Zero draws diamonds; a length past the tile's size on that
    /// axis counts as that size. Only <see cref="TilemapProjection.Hexagonal"/>
    /// reads it. A set moves the cells as a <see cref="Projection"/> set
    /// does.</remarks>
    /// <exception cref="ArgumentOutOfRangeException">The value is below zero.</exception>
    public unsafe int HexSideLength
    {
        get
        {
            uint length;
            ThrowIfFailed(NativeMethods.acacia_tilemap2d_get_hex_side_length(Entity, (IntPtr)(&length)));
            return (int)Math.Min(length, int.MaxValue);
        }
        set
        {
            ArgumentOutOfRangeException.ThrowIfNegative(value);
            ThrowIfFailed(NativeMethods.acacia_tilemap2d_set_hex_side_length(Entity, (uint)value));
        }
    }

    /// <summary>The most cells <see cref="Neighbors"/> lists.</summary>
    private const int MaxNeighbors = 8;

    /// <summary>Replace <paramref name="results"/> with the cells around
    /// <paramref name="cell"/> and return how many there are.</summary>
    /// <remarks>
    /// The cells sharing an edge come first, then the ones sharing only a
    /// corner, each counter-clockwise from +X: four and four on square,
    /// isometric and staggered grids, six and none on hexagons. Pure math:
    /// cells outside <see cref="CellBounds"/> are listed.
    /// </remarks>
    public unsafe int Neighbors(Vector2Int cell, List<Vector2Int> results)
    {
        ArgumentNullException.ThrowIfNull(results);
        int* cells = stackalloc int[MaxNeighbors * 2];
        int count;
        ThrowIfFailed(
            NativeMethods.acacia_tilemap2d_neighbors(
                Entity,
                cell.X,
                cell.Y,
                (IntPtr)cells,
                MaxNeighbors,
                (IntPtr)(&count)
            )
        );
        results.Clear();
        for (int i = 0; i < count; i++)
            results.Add(new Vector2Int(cells[2 * i], cells[2 * i + 1]));
        return count;
    }

    /// <summary>The cell value, <see cref="TileCell2D.Empty"/> for an empty
    /// cell or one outside <see cref="CellBounds"/>.</summary>
    public unsafe TileCell2D GetTile(Vector2Int cell)
    {
        int tile;
        byte flips;
        byte tint;
        ThrowIfFailed(
            NativeMethods.acacia_tilemap2d_get_tile(
                Entity,
                cell.X,
                cell.Y,
                (IntPtr)(&tile),
                (IntPtr)(&flips),
                (IntPtr)(&tint)
            )
        );
        return TileCell2D.FromNative(tile, flips, tint);
    }

    /// <summary>The root of the node instance spawned for the scene tile at
    /// the cell: a tile whose tileset entry names a node asset. Null when the
    /// cell is empty or its tile has no scene, when the scene has not spawned
    /// yet, and when the instance was destroyed.</summary>
    /// <remarks>Instances are spawned and removed in <c>PreRender</c>: after
    /// <see cref="SetTile(Vector2Int, TileCell2D)"/> the cell answers with its
    /// new instance from the next <c>PreRender</c> on, or later while the node
    /// asset still loads. A cell keeps its instance while its tile and flips
    /// stay the same, and a destroyed instance is not spawned again until the
    /// tile changes. A scene that is not a node asset is refused when the
    /// tilemap spawns it, with one error, and its cells answer null.</remarks>
    public unsafe Node? InstanceAt(Vector2Int cell)
    {
        Entity instance;
        byte found;
        ThrowIfFailed(
            NativeMethods.acacia_tilemap2d_instance_at(Entity, cell.X, cell.Y, (IntPtr)(&instance), (IntPtr)(&found))
        );
        return found != 0 ? Node.TryFromEntity(instance) : null;
    }

    /// <summary>Write the tile, flips and tint included, at the cell;
    /// <see cref="TileCell2D.Empty"/> clears it.</summary>
    /// <remarks>
    /// A tile outside <see cref="CellBounds"/> grows the bounds to hold the
    /// cell; clearing a cell outside them does nothing. The id is validated
    /// against the loaded tileset. The change renders the same frame and wall
    /// colliders are rebuilt before the next physics step.
    /// </remarks>
    public void SetTile(Vector2Int cell, TileCell2D tile) =>
        ThrowIfBoundsFailed(
            NativeMethods.acacia_tilemap2d_set_tile(Entity, cell.X, cell.Y, tile.TileId, tile.Flips, tile.Tint)
        );

    /// <summary>Deterministic seed used to break ties among equal-scoring
    /// auto-tile candidates. Defaults to <c>0</c>.</summary>
    public unsafe ulong AutoTileSeed
    {
        get
        {
            ulong seed;
            ThrowIfFailed(NativeMethods.acacia_tilemap2d_get_auto_tile_seed(Entity, (IntPtr)(&seed)));
            return seed;
        }
        set => ThrowIfFailed(NativeMethods.acacia_tilemap2d_set_auto_tile_seed(Entity, value));
    }

    /// <summary>Paint a single cell with <paramref name="terrain"/> from
    /// auto-tile <paramref name="set"/>, updating the cell and adjacent
    /// neighbors belonging to <paramref name="set"/>.</summary>
    /// <remarks>
    /// Existing tint indices on occupied cells are preserved; newly occupied
    /// cells receive tint <c>0</c>. A failed call changes no cell.
    /// </remarks>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="set"/> or
    /// <paramref name="terrain"/> is negative or out of range for the loaded
    /// tileset.</exception>
    /// <exception cref="AutoTileException">The tileset is not loaded,
    /// the set has no tile for the terrain, or growing the bounds fails.</exception>
    public unsafe void SetAutoTile(Vector2Int cell, int set, int terrain)
    {
        uint nativeSet = AutoTileNativeErrors.RequireSetIndex(set);
        uint nativeTerrain = AutoTileNativeErrors.RequireTerrainIndex(terrain);
        byte errorCode = 0;
        StatusCode status = NativeMethods.acacia_tilemap2d_set_auto_tile(
            Entity,
            cell.X,
            cell.Y,
            nativeSet,
            nativeTerrain,
            (IntPtr)(&errorCode)
        );
        AutoTileNativeErrors.ThrowIfFailed(status, errorCode, set, terrain, "Native Tilemap2D.SetAutoTile call failed");
    }

    /// <summary>Paint a batch of cells with <paramref name="terrain"/> from
    /// auto-tile <paramref name="set"/> from one snapshot, updating all painted
    /// cells and adjacent neighbors belonging to <paramref name="set"/>.</summary>
    /// <remarks>
    /// Duplicates count once and input order has no effect. Existing tint
    /// indices on occupied cells are preserved; newly occupied cells receive
    /// tint <c>0</c>. A failed call changes no cell, including when a later
    /// cell in the batch overflows bounds.
    /// </remarks>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="set"/> or
    /// <paramref name="terrain"/> is negative or out of range for the loaded
    /// tileset.</exception>
    /// <exception cref="AutoTileException">The tileset is not loaded,
    /// the set has no tile for the terrain, or growing the bounds fails.</exception>
    public unsafe void SetAutoTiles(ReadOnlySpan<Vector2Int> cells, int set, int terrain)
    {
        uint nativeSet = AutoTileNativeErrors.RequireSetIndex(set);
        uint nativeTerrain = AutoTileNativeErrors.RequireTerrainIndex(terrain);
        if (cells.Length > int.MaxValue / 2)
            throw new ArgumentOutOfRangeException(nameof(cells), cells.Length, "Too many cells for a 2D batch.");
        byte errorCode = 0;
        StatusCode status;
        if (cells.IsEmpty)
        {
            status = NativeMethods.acacia_tilemap2d_set_auto_tiles(
                Entity,
                IntPtr.Zero,
                0,
                nativeSet,
                nativeTerrain,
                (IntPtr)(&errorCode)
            );
        }
        else if (cells.Length <= MaxStackAutoTileCells)
        {
            int* packed = stackalloc int[cells.Length * 2];
            PackCells2D(cells, packed);
            status = NativeMethods.acacia_tilemap2d_set_auto_tiles(
                Entity,
                (IntPtr)packed,
                cells.Length,
                nativeSet,
                nativeTerrain,
                (IntPtr)(&errorCode)
            );
        }
        else
        {
            int[] rented = ArrayPool<int>.Shared.Rent(cells.Length * 2);
            try
            {
                fixed (int* packed = rented)
                {
                    PackCells2D(cells, packed);
                    status = NativeMethods.acacia_tilemap2d_set_auto_tiles(
                        Entity,
                        (IntPtr)packed,
                        cells.Length,
                        nativeSet,
                        nativeTerrain,
                        (IntPtr)(&errorCode)
                    );
                }
            }
            finally
            {
                ArrayPool<int>.Shared.Return(rented);
            }
        }
        AutoTileNativeErrors.ThrowIfFailed(
            status,
            errorCode,
            set,
            terrain,
            "Native Tilemap2D.SetAutoTiles call failed"
        );
    }

    /// <summary>Erase a single cell belonging to auto-tile <paramref name="set"/>
    /// and re-solve its remaining neighbors in <paramref name="set"/>.</summary>
    /// <remarks>
    /// If <paramref name="cell"/> is empty or holds a tile from another set (or
    /// no set), it is left untouched and no error is thrown.
    /// </remarks>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="set"/> is
    /// negative or out of range for the loaded tileset.</exception>
    /// <exception cref="AutoTileException">The tileset is not loaded or
    /// the native call fails.</exception>
    public unsafe void EraseAutoTile(Vector2Int cell, int set)
    {
        uint nativeSet = AutoTileNativeErrors.RequireSetIndex(set);
        byte errorCode = 0;
        StatusCode status = NativeMethods.acacia_tilemap2d_erase_auto_tile(
            Entity,
            cell.X,
            cell.Y,
            nativeSet,
            (IntPtr)(&errorCode)
        );
        AutoTileNativeErrors.ThrowIfFailed(status, errorCode, set, null, "Native Tilemap2D.EraseAutoTile call failed");
    }

    /// <summary>Erase every cell in <paramref name="cells"/> belonging to
    /// auto-tile <paramref name="set"/> and re-solve their remaining neighbors
    /// in <paramref name="set"/>.</summary>
    /// <remarks>
    /// Cells that are empty or hold tiles from another set (or no set) are left
    /// untouched and are not an error. Duplicates count once and input order
    /// has no effect.
    /// </remarks>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="set"/> is
    /// negative or out of range for the loaded tileset.</exception>
    /// <exception cref="AutoTileException">The tileset is not loaded or
    /// the native call fails.</exception>
    public unsafe void EraseAutoTiles(ReadOnlySpan<Vector2Int> cells, int set)
    {
        uint nativeSet = AutoTileNativeErrors.RequireSetIndex(set);
        if (cells.Length > int.MaxValue / 2)
            throw new ArgumentOutOfRangeException(nameof(cells), cells.Length, "Too many cells for a 2D batch.");
        byte errorCode = 0;
        StatusCode status;
        if (cells.IsEmpty)
        {
            status = NativeMethods.acacia_tilemap2d_erase_auto_tiles(
                Entity,
                IntPtr.Zero,
                0,
                nativeSet,
                (IntPtr)(&errorCode)
            );
        }
        else if (cells.Length <= MaxStackAutoTileCells)
        {
            int* packed = stackalloc int[cells.Length * 2];
            PackCells2D(cells, packed);
            status = NativeMethods.acacia_tilemap2d_erase_auto_tiles(
                Entity,
                (IntPtr)packed,
                cells.Length,
                nativeSet,
                (IntPtr)(&errorCode)
            );
        }
        else
        {
            int[] rented = ArrayPool<int>.Shared.Rent(cells.Length * 2);
            try
            {
                fixed (int* packed = rented)
                {
                    PackCells2D(cells, packed);
                    status = NativeMethods.acacia_tilemap2d_erase_auto_tiles(
                        Entity,
                        (IntPtr)packed,
                        cells.Length,
                        nativeSet,
                        (IntPtr)(&errorCode)
                    );
                }
            }
            finally
            {
                ArrayPool<int>.Shared.Return(rented);
            }
        }
        AutoTileNativeErrors.ThrowIfFailed(status, errorCode, set, null, "Native Tilemap2D.EraseAutoTiles call failed");
    }

    /// <summary>The <see cref="TintPalette"/> index of the tile at the cell;
    /// 0 for an empty cell or one outside <see cref="CellBounds"/>.</summary>
    public byte GetTint(Vector2Int cell) => GetTile(cell).Tint;

    /// <summary>Draw the tile at the cell with <see cref="TintPalette"/>
    /// index <paramref name="tint"/>.</summary>
    /// <remarks>
    /// An empty cell, as every cell outside <see cref="CellBounds"/> is, holds
    /// no tile to tint and is left unchanged. The tint changes neither
    /// colliders nor navigation.
    /// </remarks>
    public void SetTint(Vector2Int cell, byte tint) =>
        ThrowIfFailed(NativeMethods.acacia_tilemap2d_set_tint(Entity, cell.X, cell.Y, tint));

    /// <summary>The sRGB layer color every tile's color multiplies by, alpha
    /// included. White, the default, leaves the tiles as drawn.</summary>
    public unsafe Color Color
    {
        get
        {
            Color color;
            ThrowIfFailed(NativeMethods.acacia_tilemap2d_get_color(Entity, (IntPtr)(&color)));
            return color;
        }
        set
        {
            Color color = value;
            ThrowIfFailed(NativeMethods.acacia_tilemap2d_set_color(Entity, (IntPtr)(&color)));
        }
    }

    /// <summary>The sRGB colors a cell's <see cref="TileCell2D.Tint"/>
    /// indexes, index 0 first.</summary>
    /// <remarks>
    /// The palette holds at most 256 colors, one per tint index, and starts
    /// with <see cref="Color.White"/>, the untinted tile; every index past its
    /// end draws white. The getter returns a copy.
    /// </remarks>
    /// <exception cref="ArgumentNullException">The set palette is null.</exception>
    /// <exception cref="ArgumentException">The set palette holds more than 256
    /// colors or starts with a color other than white.</exception>
    public unsafe Color[] TintPalette
    {
        get
        {
            Color* colors = stackalloc Color[MaxTintPaletteColors];
            int length;
            ThrowIfFailed(
                NativeMethods.acacia_tilemap2d_get_tint_palette(
                    Entity,
                    (IntPtr)colors,
                    MaxTintPaletteColors,
                    (IntPtr)(&length)
                )
            );
            return new ReadOnlySpan<Color>(colors, length).ToArray();
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            if (value.Length > MaxTintPaletteColors)
                throw new ArgumentException(
                    $"A tint palette holds at most {MaxTintPaletteColors} colors, not {value.Length}.",
                    nameof(value)
                );
            if (value.Length > 0 && value[0] != Color.White)
                throw new ArgumentException("A tint palette starts with white.", nameof(value));
            fixed (Color* colors = value)
                ThrowIfFailed(NativeMethods.acacia_tilemap2d_set_tint_palette(Entity, (IntPtr)colors, value.Length));
        }
    }

    /// <summary>Whether the cell holds a tile whose tileset definition has a collision shape.</summary>
    public unsafe bool CellHasCollision(Vector2Int cell)
    {
        byte* has = stackalloc byte[1];
        ThrowIfFailed(NativeMethods.acacia_tilemap2d_cell_has_collision(Entity, cell.X, cell.Y, (IntPtr)has));
        return *has != 0;
    }

    /// <summary>Whether the tileset tile definition has a collision shape.</summary>
    public unsafe bool TileHasCollision(int tileId)
    {
        ThrowIfNegativeTileId(tileId);
        byte* has = stackalloc byte[1];
        ThrowIfFailed(NativeMethods.acacia_tilemap2d_tile_has_collision(Entity, tileId, (IntPtr)has));
        return *has != 0;
    }

    public unsafe bool CellHasNavigation(Vector2Int cell)
    {
        byte has = 0;
        ThrowIfFailed(NativeMethods.acacia_tilemap2d_cell_has_navigation(Entity, cell.X, cell.Y, (IntPtr)(&has)));
        return has != 0;
    }

    public unsafe bool TileHasNavigation(int tileId)
    {
        ThrowIfNegativeTileId(tileId);
        byte has = 0;
        ThrowIfFailed(NativeMethods.acacia_tilemap2d_tile_has_navigation(Entity, tileId, (IntPtr)(&has)));
        return has != 0;
    }

    /// <summary>Look up a boolean tile property. Missing key or type mismatch returns false.</summary>
    public unsafe bool TryGetTileProperty(int tileId, string key, out bool value)
    {
        ThrowIfNegativeTileId(tileId);
        byte[] keyBytes = RuntimeReferenceGuards.GetUtf8Bytes(key, nameof(key));
        byte* outValue = stackalloc byte[1];
        byte* found = stackalloc byte[1];
        fixed (byte* keyPtr = keyBytes)
        {
            ThrowIfFailed(
                NativeMethods.acacia_tilemap2d_tile_property_bool(
                    Entity,
                    tileId,
                    (IntPtr)keyPtr,
                    keyBytes.Length,
                    (IntPtr)outValue,
                    (IntPtr)found
                )
            );
        }
        value = *outValue != 0;
        return *found != 0;
    }

    /// <summary>Look up an integer tile property. Missing key or type mismatch returns false.</summary>
    public unsafe bool TryGetTileProperty(int tileId, string key, out long value)
    {
        ThrowIfNegativeTileId(tileId);
        byte[] keyBytes = RuntimeReferenceGuards.GetUtf8Bytes(key, nameof(key));
        long* outValue = stackalloc long[1];
        byte* found = stackalloc byte[1];
        fixed (byte* keyPtr = keyBytes)
        {
            ThrowIfFailed(
                NativeMethods.acacia_tilemap2d_tile_property_i64(
                    Entity,
                    tileId,
                    (IntPtr)keyPtr,
                    keyBytes.Length,
                    (IntPtr)outValue,
                    (IntPtr)found
                )
            );
        }
        value = *outValue;
        return *found != 0;
    }

    /// <summary>Look up a float tile property. Missing key or type mismatch returns false.</summary>
    public unsafe bool TryGetTileProperty(int tileId, string key, out double value)
    {
        ThrowIfNegativeTileId(tileId);
        byte[] keyBytes = RuntimeReferenceGuards.GetUtf8Bytes(key, nameof(key));
        double* outValue = stackalloc double[1];
        byte* found = stackalloc byte[1];
        fixed (byte* keyPtr = keyBytes)
        {
            ThrowIfFailed(
                NativeMethods.acacia_tilemap2d_tile_property_f64(
                    Entity,
                    tileId,
                    (IntPtr)keyPtr,
                    keyBytes.Length,
                    (IntPtr)outValue,
                    (IntPtr)found
                )
            );
        }
        value = *outValue;
        return *found != 0;
    }

    /// <summary>Look up a string tile property. Missing key or type mismatch returns false.</summary>
    public unsafe bool TryGetTileProperty(int tileId, string key, out string value)
    {
        ThrowIfNegativeTileId(tileId);
        byte[] keyBytes = RuntimeReferenceGuards.GetUtf8Bytes(key, nameof(key));
        int* length = stackalloc int[1];
        byte* found = stackalloc byte[1];
        byte* probe = stackalloc byte[256];
        fixed (byte* keyPtr = keyBytes)
        {
            ThrowIfFailed(
                NativeMethods.acacia_tilemap2d_tile_property_string(
                    Entity,
                    tileId,
                    (IntPtr)keyPtr,
                    keyBytes.Length,
                    (IntPtr)probe,
                    256,
                    (IntPtr)length,
                    (IntPtr)found
                )
            );
            if (*found == 0)
            {
                value = string.Empty;
                return false;
            }
            if (*length <= 256)
            {
                value = RuntimeReferenceGuards.GetUtf8String(new ReadOnlySpan<byte>(probe, *length));
                return true;
            }
            byte[] bytes = new byte[*length];
            fixed (byte* bufPtr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_tilemap2d_tile_property_string(
                        Entity,
                        tileId,
                        (IntPtr)keyPtr,
                        keyBytes.Length,
                        (IntPtr)bufPtr,
                        bytes.Length,
                        (IntPtr)length,
                        (IntPtr)found
                    )
                );
            }
            value = RuntimeReferenceGuards.GetUtf8String(bytes);
            return true;
        }
    }

    /// <summary>Cell containing the world position.</summary>
    /// <remarks>
    /// Converts via this tilemap's transform origin, projection, stagger, and
    /// the tileset's tile size: cells outside <see cref="CellBounds"/> are
    /// returned, not clamped.
    /// </remarks>
    public unsafe Vector2Int WorldToTile(Vector2 worldPosition)
    {
        RuntimeReferenceGuards.RequireFinite(worldPosition, nameof(worldPosition));
        int* cell = stackalloc int[2];
        TransformFrameCache.CommitPendingWrites();
        ThrowIfFailed(
            NativeMethods.acacia_tilemap2d_world_to_tile(
                Entity,
                new Vec2 { X = worldPosition.X, Y = worldPosition.Y },
                (IntPtr)cell,
                (IntPtr)(cell + 1)
            )
        );
        return new Vector2Int(cell[0], cell[1]);
    }

    /// <summary>World-space centre of the cell.</summary>
    /// <remarks>
    /// Converts via this tilemap's transform origin, projection, stagger, and
    /// the tileset's tile size; cells outside <see cref="CellBounds"/> are
    /// accepted.
    /// </remarks>
    public unsafe Vector2 TileToWorld(Vector2Int tile)
    {
        Vec2* world = stackalloc Vec2[1];
        TransformFrameCache.CommitPendingWrites();
        ThrowIfFailed(NativeMethods.acacia_tilemap2d_tile_to_world(Entity, tile.X, tile.Y, (IntPtr)world));
        return new Vector2(world->X, world->Y);
    }

    /// <summary>Cell containing the position in the tilemap's local space.</summary>
    /// <remarks>
    /// Converts via this tilemap's projection, stagger, and the tileset's
    /// tile size, without its transform: cells outside
    /// <see cref="CellBounds"/> are returned, not clamped.
    /// </remarks>
    public unsafe Vector2Int LocalToTile(Vector2 localPosition)
    {
        RuntimeReferenceGuards.RequireFinite(localPosition, nameof(localPosition));
        int* cell = stackalloc int[2];
        ThrowIfFailed(
            NativeMethods.acacia_tilemap2d_local_to_tile(
                Entity,
                new Vec2 { X = localPosition.X, Y = localPosition.Y },
                (IntPtr)cell,
                (IntPtr)(cell + 1)
            )
        );
        return new Vector2Int(cell[0], cell[1]);
    }

    /// <summary>Centre of the cell in the tilemap's local space.</summary>
    /// <remarks>
    /// Converts via this tilemap's projection, stagger, and the tileset's
    /// tile size, without its transform; cells outside
    /// <see cref="CellBounds"/> are accepted.
    /// </remarks>
    public unsafe Vector2 TileToLocal(Vector2Int tile)
    {
        Vec2 local;
        ThrowIfFailed(NativeMethods.acacia_tilemap2d_tile_to_local(Entity, tile.X, tile.Y, (IntPtr)(&local)));
        return new Vector2(local.X, local.Y);
    }

    // The most colors a tint palette holds: one per tint index.
    private const int MaxTintPaletteColors = 256;

    // Maximum cells packed on the stack for a single auto-tile batch.
    private const int MaxStackAutoTileCells = 128;

    private static unsafe void PackCells2D(ReadOnlySpan<Vector2Int> cells, int* packed)
    {
        for (int i = 0; i < cells.Length; i++)
        {
            packed[2 * i] = cells[i].X;
            packed[2 * i + 1] = cells[i].Y;
        }
    }

    private static void ThrowIfNegativeTileId(int tileId)
    {
        if (tileId < 0)
            throw new ArgumentOutOfRangeException(nameof(tileId), tileId, "Tile id must be a tileset index.");
    }

    private static void ThrowIfBoundsFailed(StatusCode status) =>
        TilemapBoundsException2D.ThrowIfFailed(status, "Native Tilemap2D call failed");

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native Tilemap2D call failed", status));
    }
}
