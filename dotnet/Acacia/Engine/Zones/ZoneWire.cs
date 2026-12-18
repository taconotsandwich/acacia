using Acacia.Engine.Serialization;

namespace Acacia.Engine.Zones;

internal static class ZoneWire
{
    internal static byte[] EncodeSchema(SettingSchema schema, ZoneResolveMode resolveMode) =>
        BinaryValueWriter.EncodeTable(SchemaValue(schema, resolveMode));

    internal static Dictionary<string, object> SchemaValue(SettingSchema schema, ZoneResolveMode resolveMode) =>
        new(StringComparer.Ordinal)
        {
            ["type_name"] = schema.TypeName,
            ["resolve_mode"] = resolveMode.ToString(),
            ["fields"] = schema.Fields.Select(field => (object)FieldValue(field)).ToArray(),
        };

    private static Dictionary<string, object> FieldValue(SettingField field)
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
        if (field.Range is SettingRange range)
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
        if (field.FormerNames.Count > 0)
            value["former_names"] = field.FormerNames.Select(name => (object)name).ToArray();
        return value;
    }

    internal static (SettingSchema Schema, ZoneResolveMode ResolveMode) DecodeSchema(byte[] bytes) =>
        Schema(BinaryValueReader.DecodeTable(bytes));

    internal static (SettingSchema Schema, ZoneResolveMode ResolveMode) Schema(
        IReadOnlyDictionary<string, object> value
    )
    {
        var fields = ((IReadOnlyList<object>)value["fields"]).Select(item =>
        {
            var field = (IReadOnlyDictionary<string, object>)item;
            var kind = Enum.Parse<SettingValueKind>((string)field["value_kind"]);
            var tagged = (IReadOnlyDictionary<string, object>)field["default_value"];
            var @default = SettingValue.FromWire(kind, tagged[kind.ToString()]);
            SettingRange? range = null;
            if (field.TryGetValue("range", out var bounds))
            {
                var table = (IReadOnlyDictionary<string, object>)bounds;
                range = new SettingRange(
                    table.TryGetValue("min", out var min) ? Convert.ToDouble(min) : null,
                    table.TryGetValue("max", out var max) ? Convert.ToDouble(max) : null
                );
            }
            var enums = ((IReadOnlyList<object>)field["enum_values"]).Select(item =>
            {
                var entry = (IReadOnlyDictionary<string, object>)item;
                return new SettingEnumValue((string)entry["name"], checked((int)(long)entry["value"]));
            });
            return new SettingField(
                (string)field["name"],
                kind,
                @default,
                Enum.Parse<SettingBlend>((string)field["blend"]),
                (string)field["label"],
                (string)field["units"],
                range,
                enums,
                field.TryGetValue("asset_type", out var assetType) ? (string)assetType : null,
                field.TryGetValue("name_scope", out var scope) ? (string)scope : null,
                field.TryGetValue("former_names", out var former)
                    ? ((IReadOnlyList<object>)former).Select(name => (string)name)
                    : null
            );
        });
        return (
            new SettingSchema((string)value["type_name"], fields),
            Enum.Parse<ZoneResolveMode>((string)value["resolve_mode"])
        );
    }
}
