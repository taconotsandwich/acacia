using System.Numerics;
using Acacia.Editor.Terrain2D;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Terrain2D;

namespace Acacia.Editor;

internal static partial class NativeEditorHostWire
{
    private static EditorHostWireValue ShapePointWireValue(ShapePoint point) =>
        EditorHostWireValue.Object(
            new Dictionary<string, EditorHostWireValue>
            {
                ["position"] = ToWireVector2(point.Position),
                ["left_tangent"] = ToWireVector2(point.LeftTangent),
                ["right_tangent"] = ToWireVector2(point.RightTangent),
                ["mode"] = EditorHostWireValue.String(point.Mode.ToString()),
                ["height"] = EditorHostWireValue.F64(point.Height),
                ["sprite_variant"] = EditorHostWireValue.I64(point.SpriteVariant),
                ["corner"] = EditorHostWireValue.Bool(point.Corner),
            }
        );

    internal static ShapePoint ShapePointValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        var point = new ShapePoint(
            Vector2Value(fields["position"]),
            Vector2Value(fields["left_tangent"]),
            Vector2Value(fields["right_tangent"]),
            DataValueReader.ParseEnum<ShapeTangentMode>(fields["mode"].AsString(), "mode"),
            checked((float)fields["height"].AsF64()),
            checked((int)fields["sprite_variant"].AsI64()),
            fields["corner"].AsBool()
        );
        _ = point.ToNative();
        return point;
    }

    private static bool TryShapeOutlineValue(EditorHostWireValue value, Type type, out object? result)
    {
        if (type == typeof(Vector2))
            result = Vector2Value(value);
        else if (type == typeof(Vector2[]))
            result = value.AsList().Select(Vector2Value).ToArray();
        else if (type == typeof(ShapePoint[]))
            result = value.AsList().Select(ShapePointValue).ToArray();
        else if (type == typeof(EditorShapeOutlineNearest))
        {
            var fields = value.AsObject();
            result = new EditorShapeOutlineNearest(
                fields["found"].AsBool(),
                checked((int)fields["segment"].AsI64()),
                checked((float)fields["t"].AsF64()),
                checked((float)fields["distance"].AsF64())
            );
        }
        else
        {
            result = null;
            return false;
        }
        return true;
    }
}
