using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Terrain2D;

namespace Acacia.Editor.Terrain2D;

/// <summary>
/// Reads and writes a Terrain2D's saved <c>Points</c>: each table carries a spline point,
/// under the keys a <c>Spline2D</c> saves, and the point's style beside it.
/// </summary>
internal static class ShapePointValues
{
    internal static readonly ComponentTypeRef Component = new("acacia.terrain.Terrain2D", "Terrain 2D");

    internal static PropertyValue Get(NodeRef node, string field) =>
        Inspector.GetValue(node, Component, new PropertyPath(field));

    internal static void Set(NodeRef node, string field, PropertyValue value) =>
        Inspector.SetValue(node, Component, new PropertyPath(field), value);

    internal static (SplinePoint2D[] Points, ShapePointStyle[] Styles) Read(NodeRef node)
    {
        var tables =
            Get(node, "Points").Items ?? throw new InvalidOperationException("Terrain points must be an array.");
        var points = new SplinePoint2D[tables.Count];
        var styles = new ShapePointStyle[tables.Count];
        for (int index = 0; index < tables.Count; index++)
        {
            var fields =
                tables[index].Fields ?? throw new InvalidOperationException("A terrain point must be a table.");
            points[index] = new SplinePoint2D(
                fields["Position"].Vector2Value,
                fields["InTangent"].Vector2Value,
                fields["OutTangent"].Vector2Value,
                DataValueReader.ParseEnum<SplineTangentMode>(fields["Mode"].StringValue!, "Mode")
            );
            styles[index] = new ShapePointStyle(
                (float)fields["Height"].FloatValue,
                checked((int)fields["SpriteVariant"].IntValue),
                fields["Corner"].BoolValue
            );
            _ = styles[index].ToNative();
        }
        return (points, styles);
    }

    internal static void Write(NodeRef node, IReadOnlyList<SplinePoint2D> points, IReadOnlyList<ShapePointStyle> styles)
    {
        if (points.Count != styles.Count)
            throw new ArgumentException("Terrain2D needs one point style per spline point.", nameof(styles));
        Set(
            node,
            "Points",
            PropertyValue.Array(points.Select((point, index) => WritePoint(point, styles[index])).ToArray())
        );
    }

    private static PropertyValue WritePoint(SplinePoint2D point, ShapePointStyle style)
    {
        _ = style.ToNative();
        var fields = new Dictionary<string, PropertyValue>(StringComparer.Ordinal)
        {
            ["Position"] = PropertyValue.Vector2(point.Position),
            ["InTangent"] = PropertyValue.Vector2(point.InTangent),
            ["OutTangent"] = PropertyValue.Vector2(point.OutTangent),
            ["Mode"] = PropertyValue.Enum(point.Mode.ToString(), nameof(SplineTangentMode)),
            ["Height"] = PropertyValue.Float(style.Height),
            ["SpriteVariant"] = PropertyValue.Int(style.SpriteVariant),
            ["Corner"] = PropertyValue.Bool(style.Corner),
        };
        return PropertyValue.Table(fields);
    }
}
