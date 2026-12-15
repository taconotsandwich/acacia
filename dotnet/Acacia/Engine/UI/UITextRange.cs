namespace Acacia.Engine.UI;

/// <summary>
/// A span of an element's text: UTF-8 byte offsets into the text, and the
/// stylesheet class the span is drawn in, empty for a span that carries only
/// its two ends.
/// </summary>
public readonly record struct UITextRange(uint Start, uint End, string Class);
