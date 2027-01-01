namespace Acacia.Engine.Zones;

[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
public sealed class ZoneFieldAttribute : Attribute
{
    /// <summary>How the field moves from the value under a zone to the zone's own.</summary>
    public required SettingBlend Blend { get; set; }
    public string Label { get; set; } = string.Empty;
    public string Units { get; set; } = string.Empty;
    public double[] Range { get; set; } = Array.Empty<double>();
    public string? AssetType { get; set; }
    public string? NameScope { get; set; }
    public string[] EnumValues { get; set; } = Array.Empty<string>();
}
