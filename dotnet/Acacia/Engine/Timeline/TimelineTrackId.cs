namespace Acacia.Engine.Timeline;

/// <summary>Stable authored id for a timeline track.</summary>
public readonly record struct TimelineTrackId
{
    public TimelineTrackId(string value)
    {
        ArgumentException.ThrowIfNullOrEmpty(value);
        Value = value;
    }

    public string Value { get; }

    public override string ToString() => Value;
}
