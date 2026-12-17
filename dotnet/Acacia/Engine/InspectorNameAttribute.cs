namespace Acacia.Engine;

[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
[NoRustTwin("Rust spells this as the name argument of the field attribute.")]
public sealed class InspectorNameAttribute : Attribute
{
    public string DisplayName { get; }

    public InspectorNameAttribute(string displayName) => DisplayName = displayName;
}
