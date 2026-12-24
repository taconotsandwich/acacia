namespace Acacia.Engine.Rendering;

/// <summary>
/// Where a renderer draws within its <see cref="SortLayer"/>: a lower order
/// draws first, so a higher order shows on top.
/// </summary>
public readonly record struct SortOrder(short Value) : IComparable<SortOrder>
{
    public int CompareTo(SortOrder other) => Value.CompareTo(other.Value);

    public static implicit operator short(SortOrder order) => order.Value;

    public static implicit operator SortOrder(short value) => new(value);
}
