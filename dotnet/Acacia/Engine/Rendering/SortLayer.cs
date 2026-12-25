namespace Acacia.Engine.Rendering;

/// <summary>
/// A sort layer of the project, by the index of its name in the project's
/// sort layer settings. A renderer on a lower layer draws first, so a higher
/// layer shows on top.
/// </summary>
public readonly record struct SortLayer(byte Index) : IComparable<SortLayer>
{
    public int CompareTo(SortLayer other) => Index.CompareTo(other.Index);

    public static implicit operator byte(SortLayer layer) => layer.Index;

    public static implicit operator SortLayer(byte index) => new(index);
}
