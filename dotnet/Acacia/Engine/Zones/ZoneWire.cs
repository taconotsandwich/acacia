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
            ["fields"] = schema.Fields.Select(field => (object)SettingSchema.EncodeFieldValue(field)).ToArray(),
        };

    internal static (SettingSchema Schema, ZoneResolveMode ResolveMode) DecodeSchema(byte[] bytes) =>
        Schema(BinaryValueReader.DecodeTable(bytes));

    internal static (SettingSchema Schema, ZoneResolveMode ResolveMode) Schema(
        IReadOnlyDictionary<string, object> value
    ) => (SettingSchema.DecodeTable(value), Enum.Parse<ZoneResolveMode>((string)value["resolve_mode"]));
}
