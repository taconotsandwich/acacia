namespace Acacia.Engine;

[System.AttributeUsage(System.AttributeTargets.Field | System.AttributeTargets.Property)]
[NoRustTwin("Rust spells this as the tooltip argument of the field attribute.")]
public sealed class TooltipAttribute : System.Attribute
{
    public string Text { get; }

    public TooltipAttribute(string text)
    {
        Text = text;
    }
}
