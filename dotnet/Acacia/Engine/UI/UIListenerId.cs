namespace Acacia.Engine.UI;

/// <summary>Identity of a registered UI listener.</summary>
public readonly record struct UIListenerId
{
    internal UIListenerId(ulong value) => Value = value;

    public ulong Value { get; }
}
