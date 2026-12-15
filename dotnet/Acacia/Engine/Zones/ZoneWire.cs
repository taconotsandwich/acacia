using Acacia.Engine.Serialization;

namespace Acacia.Engine.Zones;

internal static class ZoneWire
{
    internal static byte[] EncodeSchema(ZoneSchema schema) => BinaryValueWriter.EncodeTable(SchemaValue(schema));

    internal static Dictionary<string, object> SchemaValue(ZoneSchema schema) =>
        new(StringComparer.Ordinal)
        {
            ["type_name"] = schema.TypeName,
            ["resolve_mode"] = schema.ResolveMode.ToString(),
            ["fields"] = schema.Fields.Select(field => (object)FieldValue(field)).ToArray(),
        };

    private static Dictionary<string, object> FieldValue(ZoneFieldSchema field)
    {
        var value = new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["name"] = field.Name,
            ["value_kind"] = field.ValueKind.ToString(),
            ["default_value"] = new Dictionary<string, object>(StringComparer.Ordinal)
            {
                [field.DefaultValue.Kind.ToString()] = field.DefaultValue.WireValue,
            },
            ["blend"] = field.Blend.ToString(),
            ["label"] = field.Label,
            ["units"] = field.Units,
            ["enum_values"] = field
                .EnumValues.Select(v =>
                    (object)
                        new Dictionary<string, object>(StringComparer.Ordinal)
                        {
                            ["name"] = v.Name,
                            ["value"] = v.Value,
                        }
                )
                .ToArray(),
        };
        if (field.Range is ZoneRange range)
        {
            var bounds = new Dictionary<string, object>(StringComparer.Ordinal);
            if (range.Min is double min)
                bounds["min"] = min;
            if (range.Max is double max)
                bounds["max"] = max;
            value["range"] = bounds;
        }
        if (field.AssetType != null)
            value["asset_type"] = field.AssetType;
        if (field.NameScope != null)
            value["name_scope"] = field.NameScope;
        return value;
    }

    internal static ZoneSchema DecodeSchema(byte[] bytes) => Schema(BinaryValueReader.DecodeTable(bytes));

    internal static ZoneSchema Schema(IReadOnlyDictionary<string, object> value)
    {
        var fields = ((IReadOnlyList<object>)value["fields"]).Select(item =>
        {
            var field = (IReadOnlyDictionary<string, object>)item;
            var kind = Enum.Parse<ZoneValueKind>((string)field["value_kind"]);
            var tagged = (IReadOnlyDictionary<string, object>)field["default_value"];
            var @default = ZoneFieldValue.FromWire(kind, tagged[kind.ToString()]);
            ZoneRange? range = null;
            if (field.TryGetValue("range", out var bounds))
            {
                var table = (IReadOnlyDictionary<string, object>)bounds;
                range = new ZoneRange(
                    table.TryGetValue("min", out var min) ? Convert.ToDouble(min) : null,
                    table.TryGetValue("max", out var max) ? Convert.ToDouble(max) : null
                );
            }
            var enums = ((IReadOnlyList<object>)field["enum_values"]).Select(item =>
            {
                var entry = (IReadOnlyDictionary<string, object>)item;
                return new ZoneEnumValue((string)entry["name"], checked((int)(long)entry["value"]));
            });
            return new ZoneFieldSchema(
                (string)field["name"],
                kind,
                @default,
                Enum.Parse<ZoneBlend>((string)field["blend"]),
                (string)field["label"],
                (string)field["units"],
                range,
                enums,
                field.TryGetValue("asset_type", out var assetType) ? (string)assetType : null,
                field.TryGetValue("name_scope", out var scope) ? (string)scope : null
            );
        });
        return new ZoneSchema(
            (string)value["type_name"],
            Enum.Parse<ZoneResolveMode>((string)value["resolve_mode"]),
            fields
        );
    }
}
