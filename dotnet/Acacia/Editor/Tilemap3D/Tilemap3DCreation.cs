using Acacia.Editor.Assets;
using Acacia.Editor.Inspection;
using Acacia.Editor.Packages;
using Acacia.Editor.Tilemap;
using Acacia.Editor.Undo;
using Acacia.Editor.Windows;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Tilemap3D;

namespace Acacia.Editor.Tilemap3D;

internal static class Tilemap3DCreation
{
    [MenuItem("Assets/Create Tileset 3D From Model", Extensions = new[] { ".fbx", ".glb", ".gltf", ".obj" })]
    internal static void CreateTilesetBox() => CreateTileset("box");

    [MenuItem(
        "Assets/Create Tileset 3D From Model (Mesh Collision)",
        Extensions = new[] { ".fbx", ".glb", ".gltf", ".obj" }
    )]
    internal static void CreateTilesetMesh() => CreateTileset("mesh");

    [MenuItem(
        "Assets/Create Tileset 3D From Model (No Collision)",
        Extensions = new[] { ".fbx", ".glb", ".gltf", ".obj" }
    )]
    internal static void CreateTilesetNone() => CreateTileset("none");

    private static void CreateTileset(string collision)
    {
        if (EditorApplication.PlayModeState != PlayModeState.Edit)
            throw new InvalidOperationException("Exit play mode before creating a tileset.");
        if (!EnginePackages.GetPackages().Enabled.Contains("acacia-tilemap3d"))
            throw new InvalidOperationException("Enable the Tilemap 3D package before creating a tileset.");
        var result = EditorApi.Invoke<Tilemap3DModelSource>(
            RouteIds.EDITOR_SESSION_TILESET3D_FROM_SELECTED_MODEL,
            EditorApi.Arg("collision", collision)
        );
        EditorAssets.WriteBytes(
            result.Path,
            System.Text.Encoding.UTF8.GetBytes(result.Source),
            "Create tileset 3D from model"
        );
    }

    [MenuItem("Create/3D/Tilemap 3D")]
    internal static void Create()
    {
        if (EditorApplication.PlayModeState != PlayModeState.Edit)
            throw new InvalidOperationException("Exit play mode before creating a tilemap.");
        if (!EnginePackages.GetPackages().Enabled.Contains("acacia-tilemap3d"))
            throw new InvalidOperationException("Enable the Tilemap 3D package before creating a tilemap.");
        string path = TilemapPaintToolHost.ResolveNewDataPath("3d", "Tilemap 3D");
        using var data = new TileData3D();
        byte[] bytes = Tilemap3DValues.EncodeSource(data);
        using var scope = EditorUndo.BeginOperationScope("Create tilemap 3D");
        var id = EditorAssets.WriteBytes(path, bytes, "Create tilemap 3D");
        var node = WorldNodes.CreateNode(new NodeCreateOptions("Tilemap 3D", NodeDimension.D3));
        Inspector.AttachComponent(node, Tilemap3DValues.Component);
        Tilemap3DValues.Set(node, "TileData", PropertyValue.Asset(id));
        Selection.Set(node);
        scope.Complete();
    }
}
