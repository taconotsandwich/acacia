using System.Numerics;
using System.Text.Json;
using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Tilemap3D;

namespace Acacia.Editor;

internal static class Tilemap3DValues
{
    internal static readonly ComponentTypeRef Component = new("acacia.tilemap.Tilemap3D", "Tilemap 3D");
    private static readonly JsonSerializerOptions Json = new() { PropertyNameCaseInsensitive = true };

    internal static PropertyValue Get(NodeRef node, string name) => Inspector.GetValue(node, Component, new(name));
    internal static void Set(NodeRef node, string name, PropertyValue value) => Inspector.SetValue(node, Component, new(name), value);
    internal static Vector3 Vector(NodeRef node, string prefix) => new(
        (float)Get(node, prefix + "X").DoubleValue,
        (float)Get(node, prefix + "Y").DoubleValue,
        (float)Get(node, prefix + "Z").DoubleValue);
    internal static Tilemap3DTile[] Tiles(AssetId id) => JsonSerializer.Deserialize<Tilemap3DTile[]>(
        EditorApi.Invoke<string>(EditorRoutes.ASSETS_TILESET3D_GET_TILES, EditorApi.Arg("id", id)), Json)!;

    internal static Matrix4x4 WorldMatrix(NodeRef node)
    {
        var transform = EditorApi.Invoke<EditorTransform3D>(EditorRoutes.WORLD_WORLD_NODES_GET_TRANSFORM3_D,
            EditorApi.Arg("node", node), EditorApi.Arg("worldSpace", true));
        return Matrix4x4.CreateScale(transform.Scale) * Matrix4x4.CreateFromQuaternion(transform.Rotation) *
            Matrix4x4.CreateTranslation(transform.Position);
    }

    internal static TileData3D DecodeSource(byte[] source) => TileData3D.Decode(Convert.FromBase64String(
        SourceQuery(null, new { kind = "fromSource", source = System.Text.Encoding.UTF8.GetString(source) })));

    internal static byte[] EncodeSource(TileData3D data) => System.Text.Encoding.UTF8.GetBytes(
        SourceQuery(Convert.ToBase64String(data.Encode()), new { kind = "toSource" }));

    private static string SourceQuery(string? bytes, object operation) => JsonSerializer.Deserialize<string>(
        EditorApi.Invoke<string>(EditorRoutes.TILEMAP3D_TILE_DATA_QUERY,
            EditorApi.Arg("request", JsonSerializer.Serialize(new { bytes, operation }))), Json)!;

    internal static string NewDataPath(string name)
    {
        string stem = string.Concat(name.Select(character => char.IsLetterOrDigit(character) || character is '-' or '_' ? character : '-')).Trim('-');
        if (stem.Length == 0) stem = "Tilemap";
        return EditorApi.Invoke<string>(EditorRoutes.TILEMAP3D_RESOLVE_TILE_DATA_PATH, EditorApi.Arg("stem", stem));
    }
}

internal sealed record Tilemap3DTile(uint Id, string Name, Guid Preview, Tilemap3DPart[] Parts);
internal sealed record Tilemap3DPart(string Mesh, string Material, float[] Transform)
{
    internal Matrix4x4 Matrix => new(
        Transform[0], Transform[1], Transform[2], Transform[3],
        Transform[4], Transform[5], Transform[6], Transform[7],
        Transform[8], Transform[9], Transform[10], Transform[11],
        Transform[12], Transform[13], Transform[14], Transform[15]);
}
