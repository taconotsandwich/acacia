using Acacia.Engine.Serialization;

namespace Acacia.Engine;

public sealed class SettingSchema
{
    public string TypeName { get; }
    public IReadOnlyList<SettingField> Fields { get; }

    public SettingSchema(string typeName, IEnumerable<SettingField> fields)
    {
        TypeName = typeName;
        Fields = Array.AsReadOnly(fields.ToArray());
        Validate();
    }

    public void Validate()
    {
        if (string.IsNullOrWhiteSpace(TypeName))
        {
            throw new SettingException(SettingErrorCode.InvalidSchema, "Invalid type identity.", typeName: TypeName);
        }
        var names = new HashSet<string>(StringComparer.Ordinal);
        foreach (SettingField field in Fields)
        {
            if (!names.Add(field.Name))
            {
                throw new SettingException(
                    SettingErrorCode.InvalidSchema,
                    "Duplicate field.",
                    typeName: TypeName,
                    field: field.Name
                );
            }
            field.Validate();
        }
        var former = new HashSet<string>(StringComparer.Ordinal);
        foreach (SettingField field in Fields)
        {
            foreach (string name in field.FormerNames)
            {
                if (names.Contains(name) || !former.Add(name))
                {
                    throw new SettingException(
                        SettingErrorCode.InvalidSchema,
                        "A former name clashes with another field name.",
                        typeName: TypeName,
                        field: field.Name
                    );
                }
            }
        }
    }

    internal int FieldIndex(string name)
    {
        for (int i = 0; i < Fields.Count; i++)
        {
            if (Fields[i].Name == name)
                return i;
        }
        for (int i = 0; i < Fields.Count; i++)
        {
            if (Fields[i].FormerNames.Contains(name))
                return i;
        }
        return -1;
    }

    internal static Dictionary<string, object> EncodeFieldValue(SettingField field)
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

    internal static SettingSchema Decode(byte[] bytes) => DecodeTable(BinaryValueReader.DecodeTable(bytes));

    internal static SettingSchema DecodeTable(IReadOnlyDictionary<string, object> value) =>
        new((string)value["type_name"], DecodeFields(value));

    internal static IEnumerable<SettingField> DecodeFields(IReadOnlyDictionary<string, object> value)
    {
        return ((IReadOnlyList<object>)value["fields"]).Select(item =>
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
            var enums = ((IReadOnlyList<object>)field["enum_values"]).Select(entryItem =>
            {
                var entry = (IReadOnlyDictionary<string, object>)entryItem;
                return new SettingEnumValue((string)entry["name"], checked((int)(long)entry["value"]));
            });
            return new SettingField((string)field["name"], @default)
            {
                Blend = Enum.Parse<SettingBlend>((string)field["blend"]),
                Label = (string)field["label"],
                Units = (string)field["units"],
                Range = range,
                EnumValues = enums.ToArray(),
                AssetType = field.TryGetValue("asset_type", out var assetType) ? (string)assetType : null,
                NameScope = field.TryGetValue("name_scope", out var scope) ? (string)scope : null,
                FormerNames = field.TryGetValue("former_names", out var former)
                    ? ((IReadOnlyList<object>)former).Select(name => (string)name).ToArray()
                    : [],
            };
        });
    }
}
