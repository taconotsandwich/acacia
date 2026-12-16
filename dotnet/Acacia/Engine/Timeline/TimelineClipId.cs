namespace Acacia.Engine.Timeline;

/// <summary>Stable authored id for a timeline clip.</summary>
public readonly record struct TimelineClipId
{
    public TimelineClipId(string value)
    {
        ArgumentException.ThrowIfNullOrEmpty(value);
        Value = value;
    }

    public string Value { get; }

    public override string ToString() => Value;
}
