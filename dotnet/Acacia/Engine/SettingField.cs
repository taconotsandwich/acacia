namespace Acacia.Engine;

/// <summary>
/// One setting of a schema: its name, default and rules. <see cref="SettingSchema"/> checks it with the rest of its
/// schema.
/// </summary>
public sealed class SettingField
{
    private readonly IReadOnlyList<SettingEnumValue> _enumValues = [];
    private readonly IReadOnlyList<string> _formerNames = [];

    /// <summary>The name saved data holds the setting under.</summary>
    public string Name { get; }

    /// <summary>The kind of value the setting holds.</summary>
    public SettingValueKind ValueKind => DefaultValue.Kind;

    /// <summary>The value the setting has until a layer sets it.</summary>
    public SettingValue DefaultValue { get; }

    /// <summary>How an override moves the setting.</summary>
    public SettingBlend Blend { get; init; } = SettingBlend.Step;

    /// <summary>The name an editor shows.</summary>
    public string Label { get; init; } = "";

    /// <summary>The unit an editor shows beside the value.</summary>
    public string Units { get; init; } = "";

    /// <summary>The values a numeric setting takes.</summary>
    public SettingRange? Range { get; init; }

    /// <summary>The domain of an enum setting.</summary>
    public IReadOnlyList<SettingEnumValue> EnumValues
    {
        get => _enumValues;
        init => _enumValues = Array.AsReadOnly(value.ToArray());
    }

    /// <summary>The asset type an asset reference names.</summary>
    public string? AssetType { get; init; }

    /// <summary>The scope a name reference names a member of.</summary>
    public string? NameScope { get; init; }

    /// <summary>The names the setting had before. Saved data that uses one reads as this setting.</summary>
    public IReadOnlyList<string> FormerNames
    {
        get => _formerNames;
        init => _formerNames = Array.AsReadOnly(value.ToArray());
    }

    /// <summary>A setting that holds <paramref name="defaultValue"/> and values of its kind.</summary>
    public SettingField(string name, SettingValue defaultValue)
    {
        ArgumentNullException.ThrowIfNull(name);
        ArgumentNullException.ThrowIfNull(defaultValue);
        Name = name;
        DefaultValue = defaultValue;
    }

    private static bool IsCanonical(string name) =>
        !string.IsNullOrEmpty(name) && name.All(c => c is >= 'a' and <= 'z' or >= '0' and <= '9' or '_');

    /// <summary>Checks the setting against the rules of its kind.</summary>
    /// <exception cref="SettingException">The setting breaks a rule.</exception>
    public void Validate()
    {
        void Invalid(string message) =>
            throw new SettingException(SettingErrorCode.InvalidSchema, message, field: Name);
        if (!IsCanonical(Name))
            Invalid("A field name must be canonical snake case.");
        if (
            FormerNames.Any(n => n == Name || !IsCanonical(n))
            || FormerNames.Distinct(StringComparer.Ordinal).Count() != FormerNames.Count
        )
            Invalid("A former name must be canonical snake case, differ from the field name and be unique.");
        if (!EnumGuards.IsDefined(Blend))
            Invalid("Unknown field blend.");
        if (
            Blend == SettingBlend.Lerp
            && ValueKind
                is not (
                    SettingValueKind.Float
                    or SettingValueKind.Vector2
                    or SettingValueKind.Vector3
                    or SettingValueKind.Vector4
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
        catch (SettingException error)
        {
            throw new SettingException(SettingErrorCode.InvalidSchema, error.Message, field: Name);
        }
    }

    internal void ValidateValue(SettingValue value)
    {
        if (value == null || value.Kind != ValueKind)
            throw new SettingException(SettingErrorCode.InvalidValue, "Value kind differs from schema.", field: Name);
        foreach (double number in value.Components)
        {
            if (!double.IsFinite(number) || Range is SettingRange range && (number < range.Min || number > range.Max))
            {
                throw new SettingException(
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
                    throw new SettingException(
                        SettingErrorCode.InvalidValue,
                        "Color channels must be finite values within 0..=1.",
                        field: Name
                    );
                }
            }
        }
        if (value is SettingValue.Enum item && !EnumValues.Any(v => v.Value == item.Value))
            throw new SettingException(
                SettingErrorCode.InvalidValue,
                "Enum value is outside its declared domain.",
                field: Name
            );
        if (value is SettingValue.NameReference { Value: null })
            throw new SettingException(SettingErrorCode.InvalidValue, "NameReference cannot be null.", field: Name);
    }
}
