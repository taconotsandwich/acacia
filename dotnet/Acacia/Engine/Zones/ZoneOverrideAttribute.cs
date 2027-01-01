namespace Acacia.Engine.Zones;

[AttributeUsage(AttributeTargets.Struct)]
public sealed class ZoneOverrideAttribute : Attribute
{
    /// <summary>The name profiles store the type under. Changing it loses saved values.</summary>
    public required string TypeName { get; set; }

    /// <summary>How the zones covering a point combine for this type.</summary>
    public required ZoneResolveMode ResolveMode { get; set; }
}
