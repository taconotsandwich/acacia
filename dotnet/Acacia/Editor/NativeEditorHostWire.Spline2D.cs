using System.Numerics;
using Acacia.Editor.Terrain2D;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;

namespace Acacia.Editor;

internal static partial class NativeEditorHostWire
{
    private static EditorHostWireValue SplinePoint2DWireValue(SplinePoint2D point) =>
        EditorHostWireValue.Object(
            new Dictionary<string, EditorHostWireValue>
            {
                ["position"] = ToWireVector2(point.Position),
                ["in_tangent"] = ToWireVector2(point.InTangent),
                ["out_tangent"] = ToWireVector2(point.OutTangent),
                ["mode"] = EditorHostWireValue.String(point.Mode.ToString()),
            }
        );

    internal static SplinePoint2D SplinePoint2DValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new SplinePoint2D(
            Vector2Value(fields["position"]),
            Vector2Value(fields["in_tangent"]),
            Vector2Value(fields["out_tangent"]),
            DataValueReader.ParseEnum<SplineTangentMode>(fields["mode"].AsString(), "mode")
        );
    }

    private static bool TrySpline2DValue(EditorHostWireValue value, Type type, out object? result)
    {
        if (type == typeof(float))
            result = checked((float)value.AsF64());
        else if (type == typeof(SplinePoint2D[]))
            result = value.AsList().Select(SplinePoint2DValue).ToArray();
        else if (type == typeof(EditorSpline2DSample))
        {
            var fields = value.AsObject();
            result = new EditorSpline2DSample(
                Vector2Value(fields["position"]),
                Vector2Value(fields["tangent"]),
                checked((float)fields["rotation"].AsF64())
            );
        }
        else if (type == typeof(EditorSpline2DNearest))
        {
            var fields = value.AsObject();
            result = new EditorSpline2DNearest(
                fields["found"].AsBool(),
                checked((float)fields["fraction"].AsF64()),
                Vector2Value(fields["position"]),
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
