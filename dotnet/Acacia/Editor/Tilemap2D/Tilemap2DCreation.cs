using Acacia.Editor.Assets;
using Acacia.Editor.Inspection;
using Acacia.Editor.Packages;
using Acacia.Editor.Tilemap;
using Acacia.Editor.Undo;
using Acacia.Editor.Windows;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Tilemap2D;

namespace Acacia.Editor.Tilemap2D;

internal static class Tilemap2DCreation
{
    [MenuItem("Create/2D/Tilemap 2D")]
    internal static void Create()
    {
        if (EditorApplication.PlayModeState != PlayModeState.Edit)
            throw new InvalidOperationException("Exit play mode before creating a tilemap.");
        if (!EnginePackages.GetPackages().Enabled.Contains("acacia-tilemap"))
            throw new InvalidOperationException("Enable the Tilemaps package before creating a tilemap.");
        string path = TilemapPaintToolHost.ResolveNewDataPath("2d", "Tilemap 2D");
        using var data = new TileData2D();
        using var scope = EditorUndo.BeginOperationScope("Create tilemap 2D");
        var id = EditorAssets.WriteTileData2D(path, data, "Create tilemap 2D");
        var node = WorldNodes.CreateNode(new NodeCreateOptions("Tilemap 2D", NodeDimension.D2));
        Inspector.AttachComponent(node, Tilemap2DValues.Component);
        Tilemap2DValues.Set(node, "TileData", PropertyValue.Asset(id));
        Selection.Set(node);
        scope.Complete();
    }
}
