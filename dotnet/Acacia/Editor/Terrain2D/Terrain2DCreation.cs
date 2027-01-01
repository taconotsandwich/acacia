using System.Numerics;
using Acacia.Editor.Inspection;
using Acacia.Editor.Undo;
using Acacia.Editor.Windows;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Curves;
using Acacia.Engine.Terrain2D;

namespace Acacia.Editor.Terrain2D;

internal static class Terrain2DCreation
{
    [MenuItem("Create/2D/Terrain 2D (Closed)")]
    internal static void CreateClosed() => Create(true);

    [MenuItem("Create/2D/Terrain 2D (Open)")]
    internal static void CreateOpen() => Create(false);

    private static void Create(bool closed)
    {
        using var scope = EditorUndo.BeginOperationScope("Create terrain 2D");
        var node = WorldNodes.CreateNode(new NodeCreateOptions("Terrain 2D", NodeDimension.D2));
        Inspector.AttachComponent(node, ShapePointValues.Component);
        ShapePointValues.Set(node, "Closed", PropertyValue.Bool(closed));
        var positions = closed
            ? new[] { new Vector2(-1, -1), new Vector2(1, -1), new Vector2(1, 1), new Vector2(-1, 1) }
            : new[] { new Vector2(-1, 0), new Vector2(1, 0) };
        ShapePointValues.Write(
            node,
            positions.Select(position => new SplinePoint2D(position)).ToArray(),
            positions.Select(_ => new ShapePointStyle()).ToArray()
        );
        Selection.Set(node);
        scope.Complete();
    }
}
