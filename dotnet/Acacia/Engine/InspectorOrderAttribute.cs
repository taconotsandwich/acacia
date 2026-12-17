namespace Acacia.Engine;

[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
[NoRustTwin("Rust spells this as the order argument of the field attribute.")]
public sealed class InspectorOrderAttribute : Attribute
{
    public int Order { get; }

    public InspectorOrderAttribute(int order) => Order = order;
}
