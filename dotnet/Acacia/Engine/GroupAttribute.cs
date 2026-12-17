namespace Acacia.Engine;

[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
[NoRustTwin("Rust spells this as the group argument of the field attribute.")]
public sealed class GroupAttribute : Attribute
{
    public string Label { get; }

    public GroupAttribute(string label)
    {
        Label = label;
    }
}
