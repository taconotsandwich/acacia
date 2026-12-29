using System.Numerics;
using System.Text.Json;
using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Tilemap3D;

namespace Acacia.Editor.Tilemap3D;

internal static class Tilemap3DValues
{
    internal static readonly ComponentTypeRef Component = ComponentTypes.Tilemap3D;
    private static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true,
    };

    internal static PropertyValue Get(NodeRef node, string name) => Inspector.GetValue(node, Component, new(name));

    internal static void Set(NodeRef node, string name, PropertyValue value) =>
        Inspector.SetValue(node, Component, new(name), value);

    internal static Vector3 Vector(NodeRef node, string prefix) =>
        new(
            (float)Get(node, prefix + "X").FloatValue,
            (float)Get(node, prefix + "Y").FloatValue,
            (float)Get(node, prefix + "Z").FloatValue
        );

    internal static Tilemap3DTile[] Tiles(AssetId id) =>
        JsonSerializer
            .Deserialize<Tilemap3DTileset>(
                EditorApi.Invoke<string>(
                    RouteIds.EDITOR_SESSION_TILESET_GET_TILES,
                    EditorApi.Arg("dimension", "3d"),
                    EditorApi.Arg("id", id)
                ),
                Json
            )!
            .Tiles;

    internal static Matrix4x4 WorldMatrix(NodeRef node)
    {
        var transform = EditorApi.Invoke<NodePose3D>(
            RouteIds.EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM3D,
            EditorApi.Arg("node", node),
            EditorApi.Arg("worldSpace", true)
        );
        return Matrix4x4.CreateScale(transform.Scale)
            * Matrix4x4.CreateFromQuaternion(transform.Rotation)
            * Matrix4x4.CreateTranslation(transform.Position);
    }

    internal static TileData3D DecodeSource(byte[] source) =>
        TileData3D.FromBytes(
            Convert.FromBase64String(
                SourceQuery(null, new FromSourceOperation("fromSource", System.Text.Encoding.UTF8.GetString(source)))
            )
        );

    internal static byte[] EncodeSource(TileData3D data) =>
        System.Text.Encoding.UTF8.GetBytes(
            SourceQuery(Convert.ToBase64String(data.ToBytes()), new KindOperation("toSource"))
        );

    private static string SourceQuery(string? bytes, object operation) =>
        JsonSerializer.Deserialize<string>(
            EditorApi.Invoke<string>(
                RouteIds.EDITOR_SESSION_TILE_DATA_QUERY,
                EditorApi.Arg("dimension", "3d"),
                EditorApi.Arg("request", JsonSerializer.Serialize(new TileData3DRequest(bytes, operation), Json))
            ),
            Json
        )!;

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
            EditorApi.Arg("dimension", "3d"),
            EditorApi.Arg("stem", stem)
        );
    }

    private sealed record TileData3DRequest(string? Bytes, object Operation);

    private sealed record KindOperation(string Kind);

    private sealed record FromSourceOperation(string Kind, string Source);
}
