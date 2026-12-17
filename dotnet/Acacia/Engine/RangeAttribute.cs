namespace Acacia.Engine;

[System.AttributeUsage(System.AttributeTargets.Field | System.AttributeTargets.Property)]
[NoRustTwin("Rust spells this as the range argument of the field attribute.")]
public sealed class RangeAttribute : System.Attribute
{
    public float Min { get; }
    public float Max { get; }

    public RangeAttribute(float min, float max)
    {
        Min = min;
        Max = max;
    }
}
