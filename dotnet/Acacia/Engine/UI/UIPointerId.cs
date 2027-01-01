namespace Acacia.Engine.UI;

/// <summary>
/// One pointer over the UI, the same from the event that first reports it to the one that ends it. The mouse, each
/// finger and each pen have their own.
/// </summary>
public readonly record struct UIPointerId
{
    internal UIPointerId(ulong value) => Value = value;

    /// <summary>The number of the pointer.</summary>
    public ulong Value { get; }
}
