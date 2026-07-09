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

/// <summary>Stable registered id for a timeline marker type.</summary>
public readonly record struct MarkerTypeId(uint Value)
{
    /// <summary>Sentinel for an unresolved marker type.</summary>
    public static MarkerTypeId Unbound => new(0);

    /// <summary>True if this id is the unbound sentinel.</summary>
    public bool IsUnbound => Value == 0;
}

/// <summary>Built-in marker type ids. Values are stable v1 API ids.</summary>
public enum BuiltinMarkerTypeId : uint
{
    Signal = 1,
}

/// <summary>Convenience conversions between built-in marker ids and typed handles.</summary>
public static class BuiltinMarkerTypeIdExtensions
{
    /// <summary>Wrap a built-in marker enum value in a strongly typed handle.</summary>
    public static MarkerTypeId AsHandle(this BuiltinMarkerTypeId id) => new((uint)id);
}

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
