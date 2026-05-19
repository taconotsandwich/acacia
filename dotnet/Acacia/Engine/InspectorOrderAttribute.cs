namespace Acacia.Engine;

[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
public sealed class InspectorOrderAttribute : Attribute
{
    public int Order { get; }

    public InspectorOrderAttribute(int order) => Order = order;
}
