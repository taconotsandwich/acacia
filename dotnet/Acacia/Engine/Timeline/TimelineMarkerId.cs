namespace Acacia.Engine.Timeline;

/// <summary>Stable authored id for a timeline marker.</summary>
public readonly record struct TimelineMarkerId
{
    public TimelineMarkerId(string value)
    {
        ArgumentException.ThrowIfNullOrEmpty(value);
        Value = value;
    }

    public string Value { get; }

    public override string ToString() => Value;
}
