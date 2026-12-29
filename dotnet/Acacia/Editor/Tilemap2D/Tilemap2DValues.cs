using System.Numerics;
using System.Text.Json;
using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tilemap2D;

namespace Acacia.Editor.Tilemap2D;

internal static class Tilemap2DValues
{
    internal static readonly ComponentTypeRef Component = ComponentTypes.Tilemap2D;
    private static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true,
    };

    internal static PropertyValue Get(NodeRef node, string name) => Inspector.GetValue(node, Component, new(name));

    internal static void Set(NodeRef node, string name, PropertyValue value) =>
        Inspector.SetValue(node, Component, new(name), value);

    internal static Tilemap2DTileset Tileset(AssetId id) =>
        JsonSerializer.Deserialize<Tilemap2DTileset>(
            EditorApi.Invoke<string>(
                RouteIds.EDITOR_SESSION_TILESET_GET_TILES,
                EditorApi.Arg("dimension", "2d"),
                EditorApi.Arg("id", id)
            ),
            Json
        )!;

    internal static Tilemap2DGridSettings ReadGridSettings(NodeRef node, Tilemap2DTileset tileset)
    {
        string projection = Get(node, "Projection").StringValue ?? "Orthogonal";
        string staggerAxis = Get(node, "StaggerAxis").StringValue ?? "Y";
        string staggerIndex = Get(node, "StaggerIndex").StringValue ?? "Odd";
        var hexValue = Get(node, "HexSideLength");
        uint hexSideLength = hexValue.Kind switch
        {
            PropertyValueKind.UInt => checked((uint)Math.Min(hexValue.UIntValue, uint.MaxValue)),
            PropertyValueKind.Value => hexValue.IntValue > 0 ? (uint)Math.Min(hexValue.IntValue, uint.MaxValue) : 0u,
            _ => 0u,
        };
        int width = tileset.TileSize.Length >= 2 ? tileset.TileSize[0] : 0;
        int height = tileset.TileSize.Length >= 2 ? tileset.TileSize[1] : 0;
        return new Tilemap2DGridSettings(
            width,
            height,
            tileset.PixelsPerUnit,
            projection,
            staggerAxis,
            staggerIndex,
            hexSideLength
        );
    }

    internal static Vector2 WorldOrigin(NodeRef node)
    {
        var transform = EditorApi.Invoke<NodePose2D>(
            RouteIds.EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM2D,
            EditorApi.Arg("node", node),
            EditorApi.Arg("worldSpace", true)
        );
        return transform.Position;
    }

    internal static Vector2Int CellAt(Vector2 local, Tilemap2DGridSettings grid)
    {
        int[] cell = Query<int[]>(
            null,
            new CellAtOperation(
                "cellAt",
                [local.X, local.Y],
                [grid.TileWidth, grid.TileHeight],
                grid.PixelsPerUnit,
                grid.Projection,
                grid.StaggerAxis,
                grid.StaggerIndex,
                grid.HexSideLength
            )
        );
        return new Vector2Int(cell[0], cell[1]);
    }

    internal static float[][] CellOutline(Vector2Int cell, Tilemap2DGridSettings grid) =>
        Query<float[][]>(
            null,
            new CellOutlineOperation(
                "cellOutline",
                [cell.X, cell.Y],
                [grid.TileWidth, grid.TileHeight],
                grid.PixelsPerUnit,
                grid.Projection,
                grid.StaggerAxis,
                grid.StaggerIndex,
                grid.HexSideLength
            )
        );

    internal static float[][][] CellsPreview(IEnumerable<Vector2Int> cells, Tilemap2DGridSettings grid) =>
        Query<PreviewResponse>(
            null,
            new CellsPreviewOperation(
                "cellsPreview",
                cells.Select(cell => new[] { cell.X, cell.Y }).ToArray(),
                [grid.TileWidth, grid.TileHeight],
                grid.PixelsPerUnit,
                grid.Projection,
                grid.StaggerAxis,
                grid.StaggerIndex,
                grid.HexSideLength
            )
        ).Polygons;

    internal static float[][][] BoxPreview(RectInt area, Tilemap2DGridSettings grid) =>
        Query<PreviewResponse>(
            null,
            new BoxPreviewOperation(
                "boxPreview",
                [area.Position.X, area.Position.Y],
                [area.Size.X, area.Size.Y],
                [grid.TileWidth, grid.TileHeight],
                grid.PixelsPerUnit,
                grid.Projection,
                grid.StaggerAxis,
                grid.StaggerIndex,
                grid.HexSideLength
            )
        ).Polygons;

    internal static byte[] BoxFill(byte[] dataBytes, RectInt area, TileCell2D tile) =>
        Convert.FromBase64String(
            Query<string>(
                Convert.ToBase64String(dataBytes),
                new FillOperation(
                    "fill",
                    [area.Position.X, area.Position.Y],
                    [area.Size.X, area.Size.Y],
                    tile.TileId,
                    tile.Flips,
                    tile.Tint
                )
            )
        );

    internal static string NewDataPath(string name)
    {
        string stem = string.Concat(
                name.Select(character => char.IsLetterOrDigit(character) || character is '-' or '_' ? character : '-')
            )
            .Trim('-');
        if (stem.Length == 0)
            stem = "Tilemap";
        return EditorApi.Invoke<string>(
            RouteIds.EDITOR_SESSION_TILEMAP_RESOLVE_TILE_DATA_PATH,
            EditorApi.Arg("dimension", "2d"),
            EditorApi.Arg("stem", stem)
        );
    }

    private static T Query<T>(string? bytes, object operation) =>
        JsonSerializer.Deserialize<T>(
            EditorApi.Invoke<string>(
                RouteIds.EDITOR_SESSION_TILE_DATA_QUERY,
                EditorApi.Arg("dimension", "2d"),
                EditorApi.Arg("request", JsonSerializer.Serialize(new TileData2DRequest(bytes, operation), Json))
            ),
            Json
        )!;

    private sealed record TileData2DRequest(string? Bytes, object Operation);

    private sealed record CellAtOperation(
        string Kind,
        float[] Local,
        int[] TileSize,
        float PixelsPerUnit,
        string Projection,
        string StaggerAxis,
        string StaggerIndex,
        uint HexSideLength
    );

    private sealed record CellOutlineOperation(
        string Kind,
        int[] Cell,
        int[] TileSize,
        float PixelsPerUnit,
        string Projection,
        string StaggerAxis,
        string StaggerIndex,
        uint HexSideLength
    );

    private sealed record CellsPreviewOperation(
        string Kind,
        int[][] Cells,
        int[] TileSize,
        float PixelsPerUnit,
        string Projection,
        string StaggerAxis,
        string StaggerIndex,
        uint HexSideLength
    );

    private sealed record BoxPreviewOperation(
        string Kind,
        int[] Position,
        int[] Size,
        int[] TileSize,
        float PixelsPerUnit,
        string Projection,
        string StaggerAxis,
        string StaggerIndex,
        uint HexSideLength
    );

    private sealed record FillOperation(string Kind, int[] Position, int[] Size, int Tile, byte Flips, byte Tint);

    private sealed record PreviewResponse(float[][][] Polygons);
}
