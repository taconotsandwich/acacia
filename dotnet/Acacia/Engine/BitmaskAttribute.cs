namespace Acacia.Engine;

[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
[NoRustTwin("Rust spells this as the bitmask argument of the field attribute.")]
public sealed class BitmaskAttribute : Attribute
{
    public string[] Names { get; }

    public BitmaskAttribute(params string[] names)
    {
        Names = names;
    }
}
