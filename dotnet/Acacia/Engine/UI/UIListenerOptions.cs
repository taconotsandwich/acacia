namespace Acacia.Engine.UI;

public readonly record struct UIListenerOptions(bool Capture = false, bool Passive = false, bool Once = false);
