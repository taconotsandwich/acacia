using Acacia.Engine.Serialization;

namespace Acacia.Engine.Zones;

public sealed class ZoneFieldBlock
{
    private readonly Dictionary<string, ZoneValue<ZoneFieldValue>> _values;
    public ZoneSchema Schema { get; }

    public ZoneFieldBlock(ZoneType<ZoneFieldBlock> type)
        : this(type.Schema) { }

    internal ZoneFieldBlock(ZoneSchema schema)
    {
        Schema = schema;
        _values = schema.Fields.ToDictionary(
            f => f.Name,
            f => ZoneValue<ZoneFieldValue>.Inherit(f.DefaultValue),
            StringComparer.Ordinal
        );
    }

    public ZoneValue<ZoneFieldValue> Get(string name) =>
        _values.TryGetValue(name, out var value)
            ? value
            : throw new ZoneError(ZoneErrorCode.UnknownField, "Unknown field.", typeName: Schema.TypeName, field: name);

    public void Set(string name, ZoneValue<ZoneFieldValue> value)
    {
        var field = Schema.Fields.FirstOrDefault(field => field.Name == name)
            ?? throw new ZoneError(
                ZoneErrorCode.UnknownField,
                "Unknown field.",
                typeName: Schema.TypeName,
                field: name
            );
        field.ValidateValue(value.Value);
        _values[name] = value;
    }

    public ZoneFieldBlock Clone()
    {
        var clone = new ZoneFieldBlock(Schema);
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

    internal static ZoneFieldBlock Decode(ZoneSchema schema, byte[] bytes)
    {
        if (BinaryValueReader.DecodeValue(bytes) is not IReadOnlyList<object> fields)
            throw new ZoneError(ZoneErrorCode.InvalidValue, "Field block must be a flat list.");
        var block = new ZoneFieldBlock(schema);
        foreach (object item in fields)
        {
            var field = (IReadOnlyDictionary<string, object>)item;
            string name = (string)field["name"];
            var descriptor = schema.Fields.Single(f => f.Name == name);
            var value = ZoneFieldValue.FromWire(descriptor.ValueKind, field["value"]);
            block.Set(name, new((bool)field["overrides"], value));
        }
        return block;
    }
}
