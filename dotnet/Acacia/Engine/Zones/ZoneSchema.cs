namespace Acacia.Engine.Zones;

public readonly record struct ZoneRange
{
    public double? Min { get; }
    public double? Max { get; }
    public ZoneRange(double? min, double? max)
    {
        if (min is double a && !double.IsFinite(a) || max is double b && !double.IsFinite(b) || min > max)
            throw new ZoneError(ZoneErrorCode.InvalidSchema, "Invalid inclusive field range.");
        Min = min; Max = max;
    }
}

public readonly record struct ZoneEnumValue(string Name, int Value);

public sealed class ZoneFieldSchema
{
    public string Name { get; }
    public ZoneValueKind ValueKind { get; }
    public ZoneFieldValue DefaultValue { get; }
    public ZoneBlend Blend { get; }
    public string Label { get; }
    public string Units { get; }
    public ZoneRange? Range { get; }
    public IReadOnlyList<ZoneEnumValue> EnumValues { get; }
    public string? AssetType { get; }
    public string? NameScope { get; }

    public ZoneFieldSchema(
        string name,
        ZoneValueKind valueKind,
        ZoneFieldValue defaultValue,
        ZoneBlend blend,
        string label,
        string units,
        ZoneRange? range,
        IEnumerable<ZoneEnumValue> enumValues,
        string? assetType,
        string? nameScope)
    {
        Name = name; ValueKind = valueKind; DefaultValue = defaultValue; Blend = blend;
        Label = label; Units = units; Range = range; EnumValues = Array.AsReadOnly(enumValues.ToArray());
        AssetType = assetType; NameScope = nameScope;
        Validate();
    }

    internal void Validate()
    {
        void Invalid(string message) => throw new ZoneError(ZoneErrorCode.InvalidSchema, message, field: Name);
        if (string.IsNullOrEmpty(Name) || Name.Any(c => !(c is >= 'a' and <= 'z' or >= '0' and <= '9' or '_')))
            Invalid("A field name must be canonical snake case.");
        if (!EnumGuards.IsDefined(ValueKind) || !EnumGuards.IsDefined(Blend)) Invalid("Unknown field kind or blend.");
        if (Blend == ZoneBlend.Lerp && ValueKind is not (ZoneValueKind.F32 or ZoneValueKind.Vec2 or ZoneValueKind.Vec3
            or ZoneValueKind.Vec4 or ZoneValueKind.Color)) Invalid("Lerp requires a floating field.");
        if ((ValueKind == ZoneValueKind.NameReference) != !string.IsNullOrEmpty(NameScope)
            || ValueKind != ZoneValueKind.NameReference && NameScope != null)
        {
            Invalid("NameReference requires a name scope.");
        }
        if ((ValueKind == ZoneValueKind.AssetReference) != !string.IsNullOrEmpty(AssetType)
            || ValueKind != ZoneValueKind.AssetReference && AssetType != null)
        {
            Invalid("AssetReference requires an asset type.");
        }
        if ((ValueKind == ZoneValueKind.Enum) == (EnumValues.Count == 0)
            || EnumValues.Any(v => string.IsNullOrEmpty(v.Name))
            || EnumValues.Select(v => v.Name).Distinct(StringComparer.Ordinal).Count() != EnumValues.Count
            || EnumValues.Select(v => v.Value).Distinct().Count() != EnumValues.Count) Invalid("Invalid enum domain.");
        if (Range.HasValue && !DefaultValue.Components.Any()) Invalid("A field range requires a numeric kind.");
        try { ValidateValue(DefaultValue); }
        catch (ZoneError error) { throw new ZoneError(ZoneErrorCode.InvalidSchema, error.Message, field: Name); }
    }

    internal void ValidateValue(ZoneFieldValue value)
    {
        if (value == null || value.Kind != ValueKind)
            throw new ZoneError(ZoneErrorCode.InvalidValue, "Value kind differs from schema.", field: Name);
        foreach (double number in value.Components)
        {
            if (!double.IsFinite(number) || Range is ZoneRange range && (number < range.Min || number > range.Max))
            {
                throw new ZoneError(
                    ZoneErrorCode.InvalidValue,
                    "Field is nonfinite or outside its inclusive range.",
                    field: Name);
            }
        }
        if (value is ZoneFieldValue.Color color)
        {
            foreach (double channel in value.Components)
            {
                if (!double.IsFinite(channel) || channel < 0.0 || channel > 1.0)
                {
                    throw new ZoneError(
                        ZoneErrorCode.InvalidValue,
                        "Color channels must be finite values within 0..=1.",
                        field: Name);
                }
            }
        }
        if (value is ZoneFieldValue.Enum item && !EnumValues.Any(v => v.Value == item.Value))
            throw new ZoneError(ZoneErrorCode.InvalidValue, "Enum value is outside its declared domain.", field: Name);
        if (value is ZoneFieldValue.NameReference { Value: null })
            throw new ZoneError(ZoneErrorCode.InvalidValue, "NameReference cannot be null.", field: Name);
    }
}

public sealed class ZoneSchema
{
    public string TypeName { get; }
    public ZoneResolveMode ResolveMode { get; }
    public IReadOnlyList<ZoneFieldSchema> Fields { get; }
    public ZoneSchema(string typeName, ZoneResolveMode resolveMode, IEnumerable<ZoneFieldSchema> fields)
    {
        TypeName = typeName; ResolveMode = resolveMode; Fields = Array.AsReadOnly(fields.ToArray()); Validate();
    }
    public void Validate()
    {
        if (string.IsNullOrWhiteSpace(TypeName) || !EnumGuards.IsDefined(ResolveMode))
        {
            throw new ZoneError(
                ZoneErrorCode.InvalidSchema,
                "Invalid type identity or resolve mode.",
                typeName: TypeName);
        }
        var names = new HashSet<string>(StringComparer.Ordinal);
        foreach (ZoneFieldSchema field in Fields)
        {
            if (!names.Add(field.Name))
            {
                throw new ZoneError(
                    ZoneErrorCode.InvalidSchema,
                    "Duplicate field.",
                    typeName: TypeName,
                    field: field.Name);
            }
            field.Validate();
        }
    }
}
