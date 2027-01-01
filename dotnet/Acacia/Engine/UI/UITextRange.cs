namespace Acacia.Engine.UI;

/// <summary>
/// A span of an element's text: where it starts and ends, counted as a <see cref="string"/> of that text counts, and
/// the stylesheet class the span is drawn in, empty for a span that carries only its two ends.
/// </summary>
public readonly record struct UITextRange(int Start, int End, string Class);
