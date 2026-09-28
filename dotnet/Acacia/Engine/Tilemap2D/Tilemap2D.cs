using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Tilemap2D;

/// <summary>World-space projection mode of a <see cref="Tilemap2D"/> grid.</summary>
public enum TilemapProjection : byte
{
    /// <summary>Axis-aligned square grid.</summary>
    Orthogonal = 0,
    /// <summary>Isometric diamond grid.</summary>
    Isometric = 1,
}

/// <summary>A 2D tile grid rendered from a shared tileset.</summary>
/// <remarks>
/// Cell reads and writes use tile ids, with <c>-1</c> meaning "empty cell".
/// Collision, property, and coordinate-conversion queries read the tilemap's
/// tileset asset (collision shapes, properties, and the tile size), so they
/// fail while it is still loading. Coordinate conversion uses the tilemap's
/// own transform origin, projection, and tile size — the same math the
/// renderer and the collider generator use, so picking always agrees with
/// what is drawn.
/// </remarks>
public sealed partial class Tilemap2D : Component2D
{
    private Vector2Int _size;
    private bool _sizeRead;

    internal Tilemap2D(EntityRef entity) { Entity = entity; Transform2D = Transform2D.For(entity.Inner); }

    /// <summary>Return the entity's native Tilemap2D wrapper, throwing if absent.</summary>
    public static Tilemap2D Of(EntityRef entity) =>
        ComponentRegistry.TryGet<Tilemap2D>(entity.Inner, out var tilemap)
            ? tilemap!
            : throw new InvalidOperationException("Entity does not have a Tilemap2D component.");

    /// <summary>Grid dimensions in cells. The grid cannot be resized at runtime.</summary>
    public unsafe Vector2Int Size
    {
        get
        {
            if (_sizeRead)
                return _size;
            uint* dims = stackalloc uint[2];
            ThrowIfFailed(NativeMethods.acacia_tilemap_get_size(
                Entity.Inner, (IntPtr)dims, (IntPtr)(dims + 1)));
            _size = new Vector2Int((int)dims[0], (int)dims[1]);
            _sizeRead = true;
            return _size;
        }
    }

    /// <summary>World-space projection mode of the grid.</summary>
    public unsafe TilemapProjection Projection
    {
        get
        {
            byte* projection = stackalloc byte[1];
            ThrowIfFailed(NativeMethods.acacia_tilemap_get_projection(
                Entity.Inner, (IntPtr)projection));
            return (TilemapProjection)(*projection);
        }
    }

    /// <summary>Tile id at the cell, or <c>-1</c> for an empty cell.</summary>
    public unsafe int GetTile(int x, int y)
    {
        ThrowIfOutOfBounds(x, y);
        int* tile = stackalloc int[1];
        ThrowIfFailed(NativeMethods.acacia_tilemap_get_tile(Entity.Inner, x, y, (IntPtr)tile));
        return *tile;
    }

    /// <summary>Write the tile id at the cell; <c>-1</c> clears it.</summary>
    /// <remarks>
    /// The id is validated against the loaded tileset. The change renders the
    /// same frame and wall colliders are rebuilt before the next physics step.
    /// </remarks>
    public void SetTile(int x, int y, int tileId)
    {
        ThrowIfOutOfBounds(x, y);
        if (tileId < -1)
            throw new ArgumentOutOfRangeException(nameof(tileId), tileId, "Tile id must be -1 (empty) or a tileset index.");
        ThrowIfFailed(NativeMethods.acacia_tilemap_set_tile(Entity.Inner, x, y, tileId));
    }

    /// <summary>Whether the cell holds a tile whose tileset definition has a collision shape.</summary>
    public unsafe bool CellHasCollision(int x, int y)
    {
        ThrowIfOutOfBounds(x, y);
        byte* has = stackalloc byte[1];
        ThrowIfFailed(NativeMethods.acacia_tilemap_cell_has_collision(
            Entity.Inner, x, y, (IntPtr)has));
        return *has != 0;
    }

    /// <summary>Whether the tileset tile definition has a collision shape.</summary>
    public unsafe bool TileHasCollision(int tileId)
    {
        ThrowIfNegativeTileId(tileId);
        byte* has = stackalloc byte[1];
        ThrowIfFailed(NativeMethods.acacia_tilemap_tile_has_collision(
            Entity.Inner, tileId, (IntPtr)has));
        return *has != 0;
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
            ThrowIfFailed(NativeMethods.acacia_tilemap_tile_property_bool(
                Entity.Inner, tileId, (IntPtr)keyPtr, keyBytes.Length, (IntPtr)outValue, (IntPtr)found));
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
            ThrowIfFailed(NativeMethods.acacia_tilemap_tile_property_i64(
                Entity.Inner, tileId, (IntPtr)keyPtr, keyBytes.Length, (IntPtr)outValue, (IntPtr)found));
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
            ThrowIfFailed(NativeMethods.acacia_tilemap_tile_property_f64(
                Entity.Inner, tileId, (IntPtr)keyPtr, keyBytes.Length, (IntPtr)outValue, (IntPtr)found));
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
            ThrowIfFailed(NativeMethods.acacia_tilemap_tile_property_string(
                Entity.Inner, tileId, (IntPtr)keyPtr, keyBytes.Length, (IntPtr)probe, 256, (IntPtr)length, (IntPtr)found));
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
                ThrowIfFailed(NativeMethods.acacia_tilemap_tile_property_string(
                    Entity.Inner, tileId, (IntPtr)keyPtr, keyBytes.Length, (IntPtr)bufPtr, bytes.Length, (IntPtr)length, (IntPtr)found));
            }
            value = RuntimeReferenceGuards.GetUtf8String(bytes);
            return true;
        }
    }

    /// <summary>Cell containing the world position.</summary>
    /// <remarks>
    /// Converts via this tilemap's transform origin, projection, and the
    /// tileset's tile size: out-of-range cells are returned, not clamped, so
    /// callers range-check against <see cref="Size"/>.
    /// </remarks>
    public unsafe Vector2Int WorldToTile(Vector2 worldPosition)
    {
        RuntimeReferenceGuards.RequireFinite(worldPosition, nameof(worldPosition));
        int* cell = stackalloc int[2];
        ThrowIfFailed(NativeMethods.acacia_tilemap_world_to_tile(
            Entity.Inner,
            new Vec2 { X = worldPosition.X, Y = worldPosition.Y },
            (IntPtr)cell,
            (IntPtr)(cell + 1)));
        return new Vector2Int(cell[0], cell[1]);
    }

    /// <summary>World-space centre of the cell.</summary>
    /// <remarks>
    /// Converts via this tilemap's transform origin, projection, and the
    /// tileset's tile size; out-of-range cells are accepted.
    /// </remarks>
    public unsafe Vector2 TileToWorld(Vector2Int tile)
    {
        Vec2* world = stackalloc Vec2[1];
        ThrowIfFailed(NativeMethods.acacia_tilemap_tile_to_world(
            Entity.Inner, tile.X, tile.Y, (IntPtr)world));
        return new Vector2(world->X, world->Y);
    }

    private void ThrowIfOutOfBounds(int x, int y)
    {
        Vector2Int size = Size;
        if (x < 0 || x >= size.X)
            throw new ArgumentOutOfRangeException(nameof(x), x, $"Cell x must be within the {size.X}x{size.Y} grid.");
        if (y < 0 || y >= size.Y)
            throw new ArgumentOutOfRangeException(nameof(y), y, $"Cell y must be within the {size.X}x{size.Y} grid.");
    }

    private static void ThrowIfNegativeTileId(int tileId)
    {
        if (tileId < 0)
            throw new ArgumentOutOfRangeException(nameof(tileId), tileId, "Tile id must be a tileset index.");
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Native Tilemap2D call failed", status));
    }
}
