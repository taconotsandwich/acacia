namespace Acacia.Engine;

[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
public sealed class GroupAttribute : Attribute
{
    public string Label { get; }

    public GroupAttribute(string label)
    {
        Label = label;
    }
}
