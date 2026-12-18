namespace Acacia.Engine;

public sealed class SettingField
{
    public string Name { get; }
    public SettingValueKind ValueKind { get; }
    public SettingValue DefaultValue { get; }
    public SettingBlend Blend { get; }
    public string Label { get; }
    public string Units { get; }
    public SettingRange? Range { get; }
    public IReadOnlyList<SettingEnumValue> EnumValues { get; }
    public string? AssetType { get; }
    public string? NameScope { get; }
    public IReadOnlyList<string> FormerNames { get; }

    public SettingField(
        string name,
        SettingValueKind valueKind,
        SettingValue defaultValue,
        SettingBlend blend,
        string label,
        string units,
        SettingRange? range,
        IEnumerable<SettingEnumValue> enumValues,
        string? assetType,
        string? nameScope,
        IEnumerable<string>? formerNames = null
    )
    {
        Name = name;
        ValueKind = valueKind;
        DefaultValue = defaultValue;
        Blend = blend;
        Label = label;
        Units = units;
        Range = range;
        EnumValues = Array.AsReadOnly(enumValues.ToArray());
        AssetType = assetType;
        NameScope = nameScope;
        FormerNames = Array.AsReadOnly((formerNames ?? []).ToArray());
        Validate();
    }

    private static bool IsCanonical(string name) =>
        !string.IsNullOrEmpty(name) && name.All(c => c is >= 'a' and <= 'z' or >= '0' and <= '9' or '_');

    internal void Validate()
    {
        void Invalid(string message) => throw new SettingError(SettingErrorCode.InvalidSchema, message, field: Name);
        if (!IsCanonical(Name))
            Invalid("A field name must be canonical snake case.");
        if (
            FormerNames.Any(n => n == Name || !IsCanonical(n))
            || FormerNames.Distinct(StringComparer.Ordinal).Count() != FormerNames.Count
        )
            Invalid("A former name must be canonical snake case, differ from the field name and be unique.");
        if (!EnumGuards.IsDefined(ValueKind) || !EnumGuards.IsDefined(Blend))
            Invalid("Unknown field kind or blend.");
        if (
            Blend == SettingBlend.Lerp
            && ValueKind
                is not (
                    SettingValueKind.F32
                    or SettingValueKind.Vec2
                    or SettingValueKind.Vec3
                    or SettingValueKind.Vec4
                    or SettingValueKind.Color
                )
        )
            Invalid("Lerp requires a floating field.");
        if (
            (ValueKind == SettingValueKind.NameReference) != !string.IsNullOrEmpty(NameScope)
            || ValueKind != SettingValueKind.NameReference && NameScope != null
        )
        {
            Invalid("NameReference requires a name scope.");
        }
        if (
            (ValueKind == SettingValueKind.AssetReference) != !string.IsNullOrEmpty(AssetType)
            || ValueKind != SettingValueKind.AssetReference && AssetType != null
        )
        {
            Invalid("AssetReference requires an asset type.");
        }
        if (
            (ValueKind == SettingValueKind.Enum) == (EnumValues.Count == 0)
            || EnumValues.Any(v => string.IsNullOrEmpty(v.Name))
            || EnumValues.Select(v => v.Name).Distinct(StringComparer.Ordinal).Count() != EnumValues.Count
            || EnumValues.Select(v => v.Value).Distinct().Count() != EnumValues.Count
        )
            Invalid("Invalid enum domain.");
        if (Range.HasValue && !DefaultValue.Components.Any())
            Invalid("A field range requires a numeric kind.");
        try
        {
            ValidateValue(DefaultValue);
        }
        catch (SettingError error)
        {
            throw new SettingError(SettingErrorCode.InvalidSchema, error.Message, field: Name);
        }
    }

    internal void ValidateValue(SettingValue value)
    {
        if (value == null || value.Kind != ValueKind)
            throw new SettingError(SettingErrorCode.InvalidValue, "Value kind differs from schema.", field: Name);
        foreach (double number in value.Components)
        {
            if (!double.IsFinite(number) || Range is SettingRange range && (number < range.Min || number > range.Max))
            {
                throw new SettingError(
                    SettingErrorCode.InvalidValue,
                    "Field is nonfinite or outside its inclusive range.",
                    field: Name
                );
            }
        }
        if (value is SettingValue.Color color)
        {
            foreach (double channel in value.Components)
            {
                if (!double.IsFinite(channel) || channel < 0.0 || channel > 1.0)
                {
                    throw new SettingError(
                        SettingErrorCode.InvalidValue,
                        "Color channels must be finite values within 0..=1.",
                        field: Name
                    );
                }
            }
        }
        if (value is SettingValue.Enum item && !EnumValues.Any(v => v.Value == item.Value))
            throw new SettingError(
                SettingErrorCode.InvalidValue,
                "Enum value is outside its declared domain.",
                field: Name
            );
        if (value is SettingValue.NameReference { Value: null })
            throw new SettingError(SettingErrorCode.InvalidValue, "NameReference cannot be null.", field: Name);
    }
}
