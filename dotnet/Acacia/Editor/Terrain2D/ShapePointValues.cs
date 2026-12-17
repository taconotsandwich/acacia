using System.Numerics;
using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Terrain2D;

namespace Acacia.Editor.Terrain2D;

internal static class ShapePointValues
{
    internal static readonly ComponentTypeRef Component = new("acacia.terrain.Terrain2D", "Terrain 2D");

    internal static PropertyValue Get(NodeRef node, string field) =>
        Inspector.GetValue(node, Component, new PropertyPath(field));

    internal static void Set(NodeRef node, string field, PropertyValue value) =>
        Inspector.SetValue(node, Component, new PropertyPath(field), value);

    internal static ShapePoint[] Read(NodeRef node) =>
        (Get(node, "Points").Items ?? throw new InvalidOperationException("Terrain points must be an array."))
            .Select(ReadPoint)
            .ToArray();

    private static ShapePoint ReadPoint(PropertyValue value)
    {
        var fields = value.Fields ?? throw new InvalidOperationException("A terrain point must be a table.");
        Vector2 Vector(string name) => new((float)fields[name + "X"].FloatValue, (float)fields[name + "Y"].FloatValue);
        var point = new ShapePoint(
            Vector("Position"),
            Vector("LeftTangent"),
            Vector("RightTangent"),
            DataValueReader.ParseEnum<ShapeTangentMode>(fields["Mode"].StringValue!, "Mode"),
            (float)fields["Height"].FloatValue,
            checked((int)fields["SpriteVariant"].IntValue),
            fields["Corner"].BoolValue
        );
        _ = point.ToNative();
        return point;
    }

    internal static void Write(NodeRef node, IReadOnlyList<ShapePoint> points) =>
        Set(node, "Points", PropertyValue.Array(points.Select(WritePoint).ToArray()));

    private static PropertyValue WritePoint(ShapePoint point)
    {
        _ = point.ToNative();
        var fields = new Dictionary<string, PropertyValue>(StringComparer.Ordinal)
        {
            ["PositionX"] = PropertyValue.Float(point.Position.X),
            ["PositionY"] = PropertyValue.Float(point.Position.Y),
            ["LeftTangentX"] = PropertyValue.Float(point.LeftTangent.X),
            ["LeftTangentY"] = PropertyValue.Float(point.LeftTangent.Y),
            ["RightTangentX"] = PropertyValue.Float(point.RightTangent.X),
            ["RightTangentY"] = PropertyValue.Float(point.RightTangent.Y),
            ["Mode"] = PropertyValue.Enum(point.Mode.ToString(), nameof(ShapeTangentMode)),
            ["Height"] = PropertyValue.Float(point.Height),
            ["SpriteVariant"] = PropertyValue.Int(point.SpriteVariant),
            ["Corner"] = PropertyValue.Bool(point.Corner),
        };
        return PropertyValue.Table(fields);
    }
}
