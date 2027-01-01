using System.Buffers;
using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Tilemap;

namespace Acacia.Engine.Tilemap3D;

/// <summary>A 3D grid of tiles drawn from a shared tileset, each cell turned
/// to one of 24 orientations.</summary>
/// <remarks>
/// <para>
/// Cell reads and writes use tile ids, with <c>-1</c> meaning "empty cell".
/// Tiles live inside <see cref="CellBounds"/>: every cell outside reads as
/// empty, and writing a tile outside grows the bounds to hold it. Runtime
/// edits change the component only, never the tile data asset.
/// </para>
/// <para>
/// Coordinate conversion and raycasts use the tilemap's global transform and
/// <see cref="CellSize"/>, the same math the renderer and the collider
/// generator use. Collision and property queries read the tileset, so they
/// fail while it is still loading.
/// </para>
/// <para>
/// During script dispatch writes land when the script's writes flush.
/// <see cref="GetTile"/>, <see cref="CellHasCollision"/> and the settings
/// read through the script's own pending writes; the bounds, the used cells,
/// coordinate conversion and raycasts read the committed tilemap.
/// </para>
/// </remarks>
public sealed partial class Tilemap3D : Component3D
{
    internal Tilemap3D(Entity entity)
    {
        Entity = entity;
        if (entity.Bits != 0)
            Transform3D = Transform3D.For(entity);
    }

    /// <summary>Return the entity's native Tilemap3D wrapper, throwing if absent.</summary>
    public static Tilemap3D Of(Entity entity) =>
        ComponentRegistry.TryGet<Tilemap3D>(entity, out var tilemap)
            ? tilemap!
            : throw new InvalidOperationException("Entity does not have a Tilemap3D component.");

    /// <summary>The size of one cell in local units; every component above zero.</summary>
    /// <exception cref="ArgumentOutOfRangeException">A component is not finite or not above zero.</exception>
    public unsafe Vector3 CellSize
    {
        get
        {
            Vec3 size;
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_get_cell_size(Entity, (IntPtr)(&size)));
            return new Vector3(size.X, size.Y, size.Z);
        }
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            if (value.X <= 0f || value.Y <= 0f || value.Z <= 0f)
                throw new ArgumentOutOfRangeException(nameof(value), value, "Cell size components must be above zero.");
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_set_cell_size(Entity, CellValues.Ffi(value)));
        }
    }

    /// <summary>Where a tile sits in its cell, as a fraction of the cell:
    /// <c>(0.5, 0.5, 0.5)</c> is the centre.</summary>
    /// <remarks>Moves where tiles are drawn, not the cell
    /// <see cref="TileToWorld"/> returns.</remarks>
    /// <exception cref="ArgumentOutOfRangeException">A component is not finite.</exception>
    public unsafe Vector3 TileAnchor
    {
        get
        {
            Vec3 anchor;
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_get_tile_anchor(Entity, (IntPtr)(&anchor)));
            return new Vector3(anchor.X, anchor.Y, anchor.Z);
        }
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_set_tile_anchor(Entity, CellValues.Ffi(value)));
        }
    }

    /// <summary>How tiles cast shadows, combined with each tile's own setting:
    /// if either the map or the tile is <see cref="ShadowCastingMode.Off"/>,
    /// the tile casts nothing; else the map's mode counts if it is not
    /// <see cref="ShadowCastingMode.On"/>; else the tile's.</summary>
    /// <exception cref="ArgumentOutOfRangeException">The value is not a defined mode.</exception>
    public unsafe ShadowCastingMode ShadowCastingMode
    {
        get
        {
            byte mode;
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_get_shadow_casting_mode(Entity, (IntPtr)(&mode)));
            return (ShadowCastingMode)mode;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_set_shadow_casting_mode(Entity, (byte)value));
        }
    }

    /// <summary>Whether the tilemap receives shadows from shadow maps and
    /// screen-space contact shadows. Cloud shadows, lightmaps, probes, and
    /// ambient light are unaffected.</summary>
    public unsafe bool ReceiveShadows
    {
        get
        {
            byte receive;
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_get_receive_shadows(Entity, (IntPtr)(&receive)));
            return receive != 0;
        }
        set => ThrowIfFailed(NativeMethods.acacia_tilemap3d_set_receive_shadows(Entity, value ? (byte)1 : (byte)0));
    }

    /// <summary>How the cells sit in the horizontal plane.</summary>
    /// <exception cref="ArgumentOutOfRangeException">The value is not a defined layout.</exception>
    public unsafe TilemapCellLayout CellLayout
    {
        get
        {
            byte layout;
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_get_cell_layout(Entity, (IntPtr)(&layout)));
            return (TilemapCellLayout)layout;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_set_cell_layout(Entity, (byte)value));
        }
    }

    /// <summary>The axis whose lines alternate on the
    /// <see cref="TilemapCellLayout.Hexagonal"/> layout.</summary>
    /// <remarks>The horizontal plane is X by Z, so
    /// <see cref="TilemapStaggerAxis.Y"/> names the Z axis: rows of equal Z
    /// alternate, as a <c>Tilemap2D</c>'s rows do.</remarks>
    /// <exception cref="ArgumentOutOfRangeException">The value is not a defined axis.</exception>
    public unsafe TilemapStaggerAxis StaggerAxis
    {
        get
        {
            byte axis;
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_get_stagger_axis(Entity, (IntPtr)(&axis)));
            return (TilemapStaggerAxis)axis;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_set_stagger_axis(Entity, (byte)value));
        }
    }

    /// <summary>Which lines of the <see cref="TilemapCellLayout.Hexagonal"/>
    /// layout shift.</summary>
    /// <exception cref="ArgumentOutOfRangeException">The value is not a defined index.</exception>
    public unsafe TilemapStaggerIndex StaggerIndex
    {
        get
        {
            byte index;
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_get_stagger_index(Entity, (IntPtr)(&index)));
            return (TilemapStaggerIndex)index;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_set_stagger_index(Entity, (byte)value));
        }
    }

    /// <summary>The length in local units of a hexagon's flat side along
    /// the <see cref="StaggerAxis"/>.</summary>
    /// <remarks>Zero makes diamonds; a length past the cell size on that
    /// axis counts as that size. Only the
    /// <see cref="TilemapCellLayout.Hexagonal"/> layout reads it.</remarks>
    /// <exception cref="ArgumentOutOfRangeException">The value is not finite or is below zero.</exception>
    public unsafe float HexSideLength
    {
        get
        {
            float length;
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_get_hex_side_length(Entity, (IntPtr)(&length)));
            return length;
        }
        set
        {
            if (!float.IsFinite(value) || value < 0f)
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    value,
                    "Hex side length must be finite and not below zero."
                );
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_set_hex_side_length(Entity, value));
        }
    }

    /// <summary>The cells the tilemap stores tiles for.</summary>
    /// <remarks>
    /// <see cref="SetTile"/> grows the bounds to hold a tile written outside
    /// them; clearing a cell never shrinks them. During script dispatch this
    /// reads the committed bounds.
    /// </remarks>
    public unsafe BoundsInt CellBounds
    {
        get
        {
            int* bounds = stackalloc int[6];
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_get_cell_bounds(Entity, (IntPtr)bounds));
            return CellValues.Bounds(bounds);
        }
    }

    /// <summary>Set the cell bounds, keeping the tiles inside both the old
    /// and the new bounds and dropping the rest.</summary>
    public void ResizeBounds(BoundsInt bounds) =>
        ThrowIfFailed(
            NativeMethods.acacia_tilemap3d_resize_bounds(
                Entity,
                bounds.Position.X,
                bounds.Position.Y,
                bounds.Position.Z,
                bounds.Size.X,
                bounds.Size.Y,
                bounds.Size.Z
            )
        );

    /// <summary>Shrink <see cref="CellBounds"/> to the smallest box that
    /// holds every tile, or to <c>default</c> (the empty box at the origin)
    /// when no cell holds one.</summary>
    public void CompressBounds() => ThrowIfFailed(NativeMethods.acacia_tilemap3d_compress_bounds(Entity));

    /// <summary>The cell value, <see cref="TileCell3D.Empty"/> for an empty
    /// cell or one outside <see cref="CellBounds"/>.</summary>
    public unsafe TileCell3D GetTile(Vector3Int cell)
    {
        int tile;
        byte orientation;
        ThrowIfFailed(
            NativeMethods.acacia_tilemap3d_get_tile(
                Entity,
                cell.X,
                cell.Y,
                cell.Z,
                (IntPtr)(&tile),
                (IntPtr)(&orientation)
            )
        );
        return CellValues.Cell(tile, orientation);
    }

    /// <summary>The root of the node instance spawned for the scene tile at
    /// the cell: a tile whose tileset entry names a node asset. Null when the
    /// cell is empty or its tile has no scene, when the scene has not spawned
    /// yet, and when the instance was destroyed.</summary>
    /// <remarks>Instances are spawned and removed in <c>PreRender</c>: after
    /// a tile is set the cell answers with its new instance from the next
    /// <c>PreRender</c> on, or later while the node asset still loads. A cell
    /// keeps its instance while its tile and orientation stay the same, and a
    /// destroyed instance is not spawned again until the tile changes. A scene
    /// that is not a node asset is refused when the tilemap spawns it, with
    /// one error, and its cells answer null.</remarks>
    public unsafe Node? InstanceAt(Vector3Int cell)
    {
        Entity instance;
        byte found;
        ThrowIfFailed(
            NativeMethods.acacia_tilemap3d_instance_at(
                Entity,
                cell.X,
                cell.Y,
                cell.Z,
                (IntPtr)(&instance),
                (IntPtr)(&found)
            )
        );
        return found != 0 ? Node.TryFromEntity(instance) : null;
    }

    /// <summary>Write the tile id turned to <paramref name="orientation"/> at
    /// the cell; <c>-1</c> clears it.</summary>
    /// <remarks>
    /// A tile outside <see cref="CellBounds"/> grows the bounds to hold the
    /// cell; clearing a cell outside them does nothing. The id is validated
    /// against the loaded tileset.
    /// </remarks>
    public void SetTile(Vector3Int cell, int tileId, CellOrientation orientation = default)
    {
        CellValues.RequireTileId(tileId);
        ThrowIfBoundsFailed(
            NativeMethods.acacia_tilemap3d_set_tile(Entity, cell.X, cell.Y, cell.Z, tileId, (byte)orientation.Index)
        );
    }

    /// <summary>Deterministic seed used to break ties among equal-scoring
    /// auto-tile candidates. Defaults to <c>0</c>.</summary>
    public unsafe ulong AutoTileSeed
    {
        get
        {
            ulong seed;
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_get_auto_tile_seed(Entity, (IntPtr)(&seed)));
            return seed;
        }
        set => ThrowIfFailed(NativeMethods.acacia_tilemap3d_set_auto_tile_seed(Entity, value));
    }

    /// <summary>Paint a single 3D cell with <paramref name="terrain"/> from
    /// auto-tile <paramref name="set"/>, updating the cell and adjacent
    /// horizontal and vertical neighbors belonging to <paramref name="set"/>.</summary>
    /// <remarks>A failed call changes no cell.</remarks>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="set"/> or
    /// <paramref name="terrain"/> is negative or out of range for the loaded
    /// tileset.</exception>
    /// <exception cref="AutoTileException">The tileset is not loaded,
    /// the set has no tile for the terrain, or growing the bounds fails.</exception>
    public unsafe void SetAutoTile(Vector3Int cell, int set, int terrain)
    {
        uint nativeSet = AutoTileNativeErrors.RequireSetIndex(set);
        uint nativeTerrain = AutoTileNativeErrors.RequireTerrainIndex(terrain);
        byte errorCode = 0;
        StatusCode status = NativeMethods.acacia_tilemap3d_set_auto_tile(
            Entity,
            cell.X,
            cell.Y,
            cell.Z,
            nativeSet,
            nativeTerrain,
            (IntPtr)(&errorCode)
        );
        AutoTileNativeErrors.ThrowIfFailed(status, errorCode, set, terrain, "Native Tilemap3D.SetAutoTile call failed");
    }

    /// <summary>Paint a batch of 3D cells with <paramref name="terrain"/> from
    /// auto-tile <paramref name="set"/> from one snapshot, updating all painted
    /// cells and adjacent neighbors belonging to <paramref name="set"/>.</summary>
    /// <remarks>
    /// Duplicates count once and input order has no effect. A failed call
    /// changes no cell, including when a later cell in the batch overflows
    /// bounds.
    /// </remarks>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="set"/> or
    /// <paramref name="terrain"/> is negative or out of range for the loaded
    /// tileset.</exception>
    /// <exception cref="AutoTileException">The tileset is not loaded,
    /// the set has no tile for the terrain, or growing the bounds fails.</exception>
    public unsafe void SetAutoTiles(ReadOnlySpan<Vector3Int> cells, int set, int terrain)
    {
        uint nativeSet = AutoTileNativeErrors.RequireSetIndex(set);
        uint nativeTerrain = AutoTileNativeErrors.RequireTerrainIndex(terrain);
        if (cells.Length > int.MaxValue / 3)
            throw new ArgumentOutOfRangeException(nameof(cells), cells.Length, "Too many cells for a 3D batch.");
        byte errorCode = 0;
        StatusCode status;
        if (cells.IsEmpty)
        {
            status = NativeMethods.acacia_tilemap3d_set_auto_tiles(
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
            int* packed = stackalloc int[cells.Length * 3];
            PackCells3D(cells, packed);
            status = NativeMethods.acacia_tilemap3d_set_auto_tiles(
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
            int[] rented = ArrayPool<int>.Shared.Rent(cells.Length * 3);
            try
            {
                fixed (int* packed = rented)
                {
                    PackCells3D(cells, packed);
                    status = NativeMethods.acacia_tilemap3d_set_auto_tiles(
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
            "Native Tilemap3D.SetAutoTiles call failed"
        );
    }

    /// <summary>Erase a single 3D cell belonging to auto-tile
    /// <paramref name="set"/> and re-solve its remaining neighbors in
    /// <paramref name="set"/>.</summary>
    /// <remarks>
    /// If <paramref name="cell"/> is empty or holds a tile from another set (or
    /// no set), it is left untouched and no error is thrown.
    /// </remarks>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="set"/> is
    /// negative or out of range for the loaded tileset.</exception>
    /// <exception cref="AutoTileException">The tileset is not loaded or
    /// the native call fails.</exception>
    public unsafe void EraseAutoTile(Vector3Int cell, int set)
    {
        uint nativeSet = AutoTileNativeErrors.RequireSetIndex(set);
        byte errorCode = 0;
        StatusCode status = NativeMethods.acacia_tilemap3d_erase_auto_tile(
            Entity,
            cell.X,
            cell.Y,
            cell.Z,
            nativeSet,
            (IntPtr)(&errorCode)
        );
        AutoTileNativeErrors.ThrowIfFailed(status, errorCode, set, null, "Native Tilemap3D.EraseAutoTile call failed");
    }

    /// <summary>Erase every 3D cell in <paramref name="cells"/> belonging to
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
    public unsafe void EraseAutoTiles(ReadOnlySpan<Vector3Int> cells, int set)
    {
        uint nativeSet = AutoTileNativeErrors.RequireSetIndex(set);
        if (cells.Length > int.MaxValue / 3)
            throw new ArgumentOutOfRangeException(nameof(cells), cells.Length, "Too many cells for a 3D batch.");
        byte errorCode = 0;
        StatusCode status;
        if (cells.IsEmpty)
        {
            status = NativeMethods.acacia_tilemap3d_erase_auto_tiles(
                Entity,
                IntPtr.Zero,
                0,
                nativeSet,
                (IntPtr)(&errorCode)
            );
        }
        else if (cells.Length <= MaxStackAutoTileCells)
        {
            int* packed = stackalloc int[cells.Length * 3];
            PackCells3D(cells, packed);
            status = NativeMethods.acacia_tilemap3d_erase_auto_tiles(
                Entity,
                (IntPtr)packed,
                cells.Length,
                nativeSet,
                (IntPtr)(&errorCode)
            );
        }
        else
        {
            int[] rented = ArrayPool<int>.Shared.Rent(cells.Length * 3);
            try
            {
                fixed (int* packed = rented)
                {
                    PackCells3D(cells, packed);
                    status = NativeMethods.acacia_tilemap3d_erase_auto_tiles(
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
        AutoTileNativeErrors.ThrowIfFailed(status, errorCode, set, null, "Native Tilemap3D.EraseAutoTiles call failed");
    }

    /// <summary>Write one tile id and orientation to every cell of
    /// <paramref name="area"/>; <c>-1</c> clears them.</summary>
    /// <remarks>A tile grows <see cref="CellBounds"/> to hold the box and is
    /// validated like <see cref="SetTile"/>.</remarks>
    public void BoxFill(BoundsInt area, int tileId, CellOrientation orientation = default)
    {
        CellValues.RequireTileId(tileId);
        ThrowIfBoundsFailed(
            NativeMethods.acacia_tilemap3d_box_fill(
                Entity,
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

    /// <summary>Empty every cell, keeping <see cref="CellBounds"/>.</summary>
    public void ClearAllCells() => ThrowIfFailed(NativeMethods.acacia_tilemap3d_clear_all_cells(Entity));

    /// <summary>How many cells hold a tile.</summary>
    public unsafe int UsedCellCount
    {
        get
        {
            int count;
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_get_used_cell_count(Entity, (IntPtr)(&count)));
            return count;
        }
    }

    /// <summary>Replace <paramref name="results"/> with the cells that hold a tile
    /// and return how many there are.</summary>
    public unsafe int GetUsedCells(List<Vector3Int> results)
    {
        ArgumentNullException.ThrowIfNull(results);
        int count;
        ThrowIfFailed(NativeMethods.acacia_tilemap3d_get_used_cells(Entity, IntPtr.Zero, 0, (IntPtr)(&count)));
        int[] cells = new int[count * 3];
        fixed (int* ptr = cells)
            ThrowIfFailed(NativeMethods.acacia_tilemap3d_get_used_cells(Entity, (IntPtr)ptr, count, (IntPtr)(&count)));
        return CellValues.Fill(results, cells, count);
    }

    /// <summary>Replace <paramref name="results"/> with the cells that hold
    /// <paramref name="tileId"/> and return how many there are.</summary>
    public unsafe int GetUsedCellsByTile(int tileId, List<Vector3Int> results)
    {
        ThrowIfNegativeTileId(tileId);
        ArgumentNullException.ThrowIfNull(results);
        int count;
        ThrowIfFailed(
            NativeMethods.acacia_tilemap3d_get_used_cells_by_tile(Entity, tileId, IntPtr.Zero, 0, (IntPtr)(&count))
        );
        int[] cells = new int[count * 3];
        fixed (int* ptr = cells)
            ThrowIfFailed(
                NativeMethods.acacia_tilemap3d_get_used_cells_by_tile(
                    Entity,
                    tileId,
                    (IntPtr)ptr,
                    count,
                    (IntPtr)(&count)
                )
            );
        return CellValues.Fill(results, cells, count);
    }

    /// <summary>The most cells <see cref="Neighbors"/> lists.</summary>
    private const int MaxNeighbors = 10;

    /// <summary>Replace <paramref name="results"/> with the cells around
    /// <paramref name="cell"/> and return how many there are.</summary>
    /// <remarks>
    /// The cells sharing a face come first: the ones beside it in its layer,
    /// counter-clockwise seen from above from +X, then the one above and the
    /// one below. The ones in its layer sharing only an edge follow, in the
    /// same turn. Square cells have four beside them and four at their
    /// edges; hexagonal cells six and none. Pure math: cells outside
    /// <see cref="CellBounds"/> are listed.
    /// </remarks>
    public unsafe int Neighbors(Vector3Int cell, List<Vector3Int> results)
    {
        ArgumentNullException.ThrowIfNull(results);
        int* cells = stackalloc int[MaxNeighbors * 3];
        int count;
        ThrowIfFailed(
            NativeMethods.acacia_tilemap3d_neighbors(
                Entity,
                cell.X,
                cell.Y,
                cell.Z,
                (IntPtr)cells,
                MaxNeighbors,
                (IntPtr)(&count)
            )
        );
        return CellValues.Fill(results, new ReadOnlySpan<int>(cells, MaxNeighbors * 3), count);
    }

    /// <summary>Cell containing the world position.</summary>
    /// <remarks>Cells outside <see cref="CellBounds"/> are returned, not clamped.</remarks>
    public unsafe Vector3Int WorldToTile(Vector3 worldPosition)
    {
        RuntimeReferenceGuards.RequireFinite(worldPosition, nameof(worldPosition));
        int* cell = stackalloc int[3];
        TransformFrameCache.CommitPendingWrites();
        ThrowIfFailed(
            NativeMethods.acacia_tilemap3d_world_to_tile(Entity, CellValues.Ffi(worldPosition), (IntPtr)cell)
        );
        return new Vector3Int(cell[0], cell[1], cell[2]);
    }

    /// <summary>World-space centre of the cell, whatever <see cref="TileAnchor"/> is.</summary>
    /// <remarks>Cells outside <see cref="CellBounds"/> are accepted.</remarks>
    public unsafe Vector3 TileToWorld(Vector3Int tile)
    {
        Vec3 world;
        TransformFrameCache.CommitPendingWrites();
        ThrowIfFailed(NativeMethods.acacia_tilemap3d_tile_to_world(Entity, tile.X, tile.Y, tile.Z, (IntPtr)(&world)));
        return new Vector3(world.X, world.Y, world.Z);
    }

    /// <summary>Cell containing the position in the tilemap's local space.</summary>
    public unsafe Vector3Int LocalToTile(Vector3 localPosition)
    {
        RuntimeReferenceGuards.RequireFinite(localPosition, nameof(localPosition));
        int* cell = stackalloc int[3];
        ThrowIfFailed(
            NativeMethods.acacia_tilemap3d_local_to_tile(Entity, CellValues.Ffi(localPosition), (IntPtr)cell)
        );
        return new Vector3Int(cell[0], cell[1], cell[2]);
    }

    /// <summary>Centre of the cell in the tilemap's local space.</summary>
    public unsafe Vector3 TileToLocal(Vector3Int tile)
    {
        Vec3 local;
        ThrowIfFailed(NativeMethods.acacia_tilemap3d_tile_to_local(Entity, tile.X, tile.Y, tile.Z, (IntPtr)(&local)));
        return new Vector3(local.X, local.Y, local.Z);
    }

    /// <summary>Cast a world-space ray through the cells and find the first
    /// cell that holds a tile no further than <paramref name="maxDistance"/>.</summary>
    /// <remarks>Distances are in world units. A zero direction misses.</remarks>
    /// <exception cref="ArgumentOutOfRangeException">
    /// The origin or direction is not finite, or <paramref name="maxDistance"/>
    /// is NaN or negative.
    /// </exception>
    public unsafe bool Raycast(Vector3 worldOrigin, Vector3 worldDirection, float maxDistance, out CellHit hit)
    {
        CellValues.RequireRay(worldOrigin, worldDirection, maxDistance);
        int* cell = stackalloc int[3];
        int* normal = stackalloc int[3];
        float distance;
        int tile;
        byte orientation;
        byte found;
        TransformFrameCache.CommitPendingWrites();
        ThrowIfFailed(
            NativeMethods.acacia_tilemap3d_raycast(
                Entity,
                CellValues.Ffi(worldOrigin),
                CellValues.Ffi(worldDirection),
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

    /// <summary>Whether the cell holds a tile whose tileset definition has a collision shape.</summary>
    public unsafe bool CellHasCollision(Vector3Int cell)
    {
        byte has;
        ThrowIfFailed(
            NativeMethods.acacia_tilemap3d_cell_has_collision(Entity, cell.X, cell.Y, cell.Z, (IntPtr)(&has))
        );
        return has != 0;
    }

    /// <summary>Whether the tileset tile definition has a collision shape.</summary>
    public unsafe bool TileHasCollision(int tileId)
    {
        ThrowIfNegativeTileId(tileId);
        byte has;
        ThrowIfFailed(NativeMethods.acacia_tilemap3d_tile_has_collision(Entity, tileId, (IntPtr)(&has)));
        return has != 0;
    }

    /// <summary>Look up a boolean tile property. Missing key or type mismatch returns false.</summary>
    public unsafe bool TryGetTileProperty(int tileId, string key, out bool value)
    {
        ThrowIfNegativeTileId(tileId);
        byte[] keyBytes = RuntimeReferenceGuards.GetUtf8Bytes(key, nameof(key));
        byte outValue;
        byte found;
        fixed (byte* keyPtr = keyBytes)
            ThrowIfFailed(
                NativeMethods.acacia_tilemap3d_tile_property_bool(
                    Entity,
                    tileId,
                    (IntPtr)keyPtr,
                    keyBytes.Length,
                    (IntPtr)(&outValue),
                    (IntPtr)(&found)
                )
            );
        value = outValue != 0;
        return found != 0;
    }

    /// <summary>Look up an integer tile property. Missing key or type mismatch returns false.</summary>
    public unsafe bool TryGetTileProperty(int tileId, string key, out long value)
    {
        ThrowIfNegativeTileId(tileId);
        byte[] keyBytes = RuntimeReferenceGuards.GetUtf8Bytes(key, nameof(key));
        long outValue;
        byte found;
        fixed (byte* keyPtr = keyBytes)
            ThrowIfFailed(
                NativeMethods.acacia_tilemap3d_tile_property_i64(
                    Entity,
                    tileId,
                    (IntPtr)keyPtr,
                    keyBytes.Length,
                    (IntPtr)(&outValue),
                    (IntPtr)(&found)
                )
            );
        value = outValue;
        return found != 0;
    }

    /// <summary>Look up a float tile property. Missing key or type mismatch returns false.</summary>
    public unsafe bool TryGetTileProperty(int tileId, string key, out double value)
    {
        ThrowIfNegativeTileId(tileId);
        byte[] keyBytes = RuntimeReferenceGuards.GetUtf8Bytes(key, nameof(key));
        double outValue;
        byte found;
        fixed (byte* keyPtr = keyBytes)
            ThrowIfFailed(
                NativeMethods.acacia_tilemap3d_tile_property_f64(
                    Entity,
                    tileId,
                    (IntPtr)keyPtr,
                    keyBytes.Length,
                    (IntPtr)(&outValue),
                    (IntPtr)(&found)
                )
            );
        value = outValue;
        return found != 0;
    }

    /// <summary>Look up a string tile property. Missing key or type mismatch returns false.</summary>
    public unsafe bool TryGetTileProperty(int tileId, string key, out string value)
    {
        ThrowIfNegativeTileId(tileId);
        byte[] keyBytes = RuntimeReferenceGuards.GetUtf8Bytes(key, nameof(key));
        int length;
        byte found;
        byte* probe = stackalloc byte[256];
        fixed (byte* keyPtr = keyBytes)
        {
            ThrowIfFailed(
                NativeMethods.acacia_tilemap3d_tile_property_string(
                    Entity,
                    tileId,
                    (IntPtr)keyPtr,
                    keyBytes.Length,
                    (IntPtr)probe,
                    256,
                    (IntPtr)(&length),
                    (IntPtr)(&found)
                )
            );
            if (found == 0)
            {
                value = string.Empty;
                return false;
            }
            if (length <= 256)
            {
                value = RuntimeReferenceGuards.GetUtf8String(new ReadOnlySpan<byte>(probe, length));
                return true;
            }
            byte[] bytes = new byte[length];
            fixed (byte* bufPtr = bytes)
                ThrowIfFailed(
                    NativeMethods.acacia_tilemap3d_tile_property_string(
                        Entity,
                        tileId,
                        (IntPtr)keyPtr,
                        keyBytes.Length,
                        (IntPtr)bufPtr,
                        bytes.Length,
                        (IntPtr)(&length),
                        (IntPtr)(&found)
                    )
                );
            value = RuntimeReferenceGuards.GetUtf8String(bytes);
            return true;
        }
    }

    private const int MaxStackAutoTileCells = 128;

    private static unsafe void PackCells3D(ReadOnlySpan<Vector3Int> cells, int* packed)
    {
        for (int i = 0; i < cells.Length; i++)
        {
            packed[3 * i] = cells[i].X;
            packed[3 * i + 1] = cells[i].Y;
            packed[3 * i + 2] = cells[i].Z;
        }
    }

    private static void ThrowIfNegativeTileId(int tileId)
    {
        if (tileId < 0)
            throw new ArgumentOutOfRangeException(nameof(tileId), tileId, "Tile id must be a tileset index.");
    }

    private static void ThrowIfBoundsFailed(StatusCode status) =>
        TilemapBoundsException3D.ThrowIfFailed(status, "Native Tilemap3D call failed");

    private static void ThrowIfFailed(StatusCode status) =>
        NativeErrors.ThrowIfFailed(status, "Native Tilemap3D call failed");
}
