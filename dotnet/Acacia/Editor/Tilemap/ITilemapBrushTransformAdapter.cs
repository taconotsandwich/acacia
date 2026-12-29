namespace Acacia.Editor.Tilemap;

internal interface ITilemapBrushTransformAdapter
{
    object ToWire();
    object Parse(IReadOnlyDictionary<string, EditorHostWireValue> fields);
    bool ApplyParsed(object parsed);
}
