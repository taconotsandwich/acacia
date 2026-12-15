namespace Acacia.Engine.Zones;

[AttributeUsage(AttributeTargets.Struct)]
public sealed class ZoneOverrideAttribute : Attribute
{
    public string TypeName { get; set; } = string.Empty;
    public ZoneResolveMode ResolveMode { get; set; }
}
