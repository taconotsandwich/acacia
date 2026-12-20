namespace Acacia.Engine.UI;

/// <summary>Keyboard event data for <c>"keydown"</c> and <c>"keyup"</c>.</summary>
public sealed class KeyboardEvent : UIEvent
{
    internal KeyboardEvent(in UIEventInit init, string key, bool shiftKey, bool ctrlKey, bool altKey, bool metaKey)
        : base(in init)
    {
        Key = key;
        ShiftKey = shiftKey;
        CtrlKey = ctrlKey;
        AltKey = altKey;
        MetaKey = metaKey;
    }

    public string Key { get; }
    public bool ShiftKey { get; }
    public bool CtrlKey { get; }
    public bool AltKey { get; }
    public bool MetaKey { get; }
}
