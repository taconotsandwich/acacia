namespace Acacia.Engine.Timeline;

/// <summary>Stable authored id for a timeline editor group.</summary>
public readonly record struct TimelineGroupId
{
    public TimelineGroupId(string value)
    {
        ArgumentException.ThrowIfNullOrEmpty(value);
        Value = value;
    }

    public string Value { get; }

    public override string ToString() => Value;
}
