using System.Numerics;
using Acacia.Editor.Terrain2D;
using Acacia.Engine.Terrain2D;

namespace Acacia.Editor;

internal static partial class NativeEditorHostWire
{
    private static EditorHostWireValue ShapePointStyleWireValue(ShapePointStyle style) =>
        EditorHostWireValue.Object(
            new Dictionary<string, EditorHostWireValue>
            {
                ["height"] = EditorHostWireValue.F64(style.Height),
                ["sprite_variant"] = EditorHostWireValue.I64(style.SpriteVariant),
                ["corner"] = EditorHostWireValue.Bool(style.Corner),
            }
        );

    internal static ShapePointStyle ShapePointStyleValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        var style = new ShapePointStyle(
            checked((float)fields["height"].AsF64()),
            checked((int)fields["sprite_variant"].AsI64()),
            fields["corner"].AsBool()
        );
        _ = style.ToNative();
        return style;
    }

    private static bool TryTerrain2DValue(EditorHostWireValue value, Type type, out object? result)
    {
        if (type == typeof(Vector2[]))
            result = value.AsList().Select(Vector2Value).ToArray();
        else if (type == typeof(EditorTerrain2DSplitStyle))
        {
            var fields = value.AsObject();
            result = new EditorTerrain2DSplitStyle(
                fields["found"].AsBool(),
                checked((int)fields["index"].AsI64()),
                ShapePointStyleValue(fields["style"])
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
