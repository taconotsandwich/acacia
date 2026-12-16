namespace Acacia.Engine;

[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
public sealed class BitmaskAttribute : Attribute
{
    public string[] Names { get; }

    public BitmaskAttribute(params string[] names)
    {
        Names = names;
    }
}
