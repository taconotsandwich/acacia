namespace Acacia.Engine.Timeline;

/// <summary>Stable authored id for a timeline binding slot.</summary>
public readonly record struct TimelineBindingId
{
    public TimelineBindingId(string value)
    {
        ArgumentException.ThrowIfNullOrEmpty(value);
        Value = value;
    }

    public string Value { get; }

    public override string ToString() => Value;
}
