using Acacia.Engine.Serialization;

namespace Acacia.Engine;

public sealed class SettingBlock
{
    private readonly Dictionary<string, SettingOverride<SettingValue>> _values;
    public SettingSchema Schema { get; }

    public SettingBlock(SettingSchema schema)
    {
        Schema = schema;
        _values = schema.Fields.ToDictionary(
            f => f.Name,
            f => SettingOverride<SettingValue>.Inherit(f.DefaultValue),
            StringComparer.Ordinal
        );
    }

    public SettingOverride<SettingValue> Get(string name) => _values[Resolve(name).Name];

    public void Set(string name, SettingOverride<SettingValue> value)
    {
        var field = Resolve(name);
        field.ValidateValue(value.Value);
        _values[field.Name] = value;
    }

    private SettingField Resolve(string name)
    {
        int index = Schema.FieldIndex(name);
        return index < 0
            ? throw new SettingException(
                SettingErrorCode.UnknownField,
                "Unknown field.",
                typeName: Schema.TypeName,
                field: name
            )
            : Schema.Fields[index];
    }

    public SettingBlock Clone()
    {
        var clone = new SettingBlock(Schema);
        foreach (var pair in _values)
            clone._values[pair.Key] = pair.Value;
        return clone;
    }

    internal byte[] Encode()
    {
        object[] fields = Schema
            .Fields.Select(field =>
            {
                var value = _values[field.Name];
                field.ValidateValue(value.Value);
                return (object)
                    new Dictionary<string, object>(StringComparer.Ordinal)
                    {
                        ["name"] = field.Name,
                        ["overrides"] = value.Overrides,
                        ["value"] = value.Value.WireValue,
                    };
            })
            .ToArray();
        return BinaryValueWriter.EncodeValue(fields);
    }

    internal static SettingBlock Decode(SettingSchema schema, byte[] bytes)
    {
        if (BinaryValueReader.DecodeValue(bytes) is not IReadOnlyList<object> fields)
            throw new SettingException(SettingErrorCode.InvalidValue, "Field block must be a flat list.");
        var block = new SettingBlock(schema);
        var seen = new HashSet<string>(StringComparer.Ordinal);
        foreach (object item in fields)
        {
            var field = (IReadOnlyDictionary<string, object>)item;
            string name = (string)field["name"];
            var descriptor = block.Resolve(name);
            if (!seen.Add(descriptor.Name))
            {
                throw new SettingException(
                    SettingErrorCode.InvalidValue,
                    "Duplicate field.",
                    typeName: schema.TypeName,
                    field: descriptor.Name
                );
            }
            var value = SettingValue.FromWire(descriptor.ValueKind, field["value"]);
            block.Set(name, new((bool)field["overrides"], value));
        }
        return block;
    }
}
