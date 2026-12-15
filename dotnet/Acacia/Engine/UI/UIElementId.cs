namespace Acacia.Engine.UI;

/// <summary>Identity of one element of a mounted UI document.</summary>
public readonly record struct UIElementId(ulong Slot, uint Generation)
{
    /// <summary>The identity no element ever has.</summary>
    public static UIElementId None => default;

    /// <summary>Whether this names no element.</summary>
    public bool IsNone => Slot == 0 && Generation == 0;
}
