namespace Acacia.Engine.UI;

/// <summary>Keyboard event data for <c>"keydown"</c> and <c>"keyup"</c>.</summary>
public sealed class KeyboardEvent : UIEvent
{
    internal KeyboardEvent(
        in UIEventInit init,
        string key,
        bool shiftKey,
        bool ctrlKey,
        bool altKey,
        bool metaKey,
        bool repeat
    )
        : base(in init)
    {
        Key = key;
        ShiftKey = shiftKey;
        CtrlKey = ctrlKey;
        AltKey = altKey;
        MetaKey = metaKey;
        Repeat = repeat;
    }

    public string Key { get; }
    public bool ShiftKey { get; }
    public bool CtrlKey { get; }
    public bool AltKey { get; }
    public bool MetaKey { get; }

    /// <summary>
    /// Whether the key was already held, so this <c>"keydown"</c> is an auto-repeat. Always false
    /// for <c>"keyup"</c>.
    /// </summary>
    public bool Repeat { get; }
}
