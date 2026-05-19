namespace Acacia.Engine;

[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
public sealed class InspectorNameAttribute : Attribute
{
    public string DisplayName { get; }

    public InspectorNameAttribute(string displayName) => DisplayName = displayName;
}
