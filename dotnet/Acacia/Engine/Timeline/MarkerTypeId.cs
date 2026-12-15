namespace Acacia.Engine.Timeline;

/// <summary>Stable registered id for a timeline marker type.</summary>
public readonly record struct MarkerTypeId(uint Value)
{
    /// <summary>Sentinel for an unresolved marker type.</summary>
    public static MarkerTypeId Unbound => new(0);

    /// <summary>True if this id is the unbound sentinel.</summary>
    public bool IsUnbound => Value == 0;
}
