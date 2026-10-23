using System.Numerics;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Undo;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Terrain2D;

namespace Acacia.Editor;

internal static class Terrain2DCreation
{
    [MenuItem("Create/2D/Terrain 2D (Closed)")]
    internal static void CreateClosed() => Create(false);

    [MenuItem("Create/2D/Terrain 2D (Open)")]
    internal static void CreateOpen() => Create(true);

    private static void Create(bool open)
    {
        using var scope = EditorUndo.BeginOperationScope("Create terrain 2D");
        var node = WorldNodes.CreateNode(new NodeCreateOptions("Terrain 2D", NodeDimension.D2));
        Inspector.AttachComponent(node, ShapePointValues.Component);
        ShapePointValues.Set(node, "IsOpenEnded", PropertyValue.Bool(open));
        var positions = open
            ? new[] { new Vector2(-1, 0), new Vector2(1, 0) }
            : new[] { new Vector2(-1, -1), new Vector2(1, -1), new Vector2(1, 1), new Vector2(-1, 1) };
        ShapePointValues.Write(node, positions.Select(position => new ShapePoint(position)).ToArray());
        Selection.Set(node);
    }
}
