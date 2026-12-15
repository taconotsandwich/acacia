namespace Acacia.Engine.UI;

/// <summary>
/// A CSS selector list, such as <c>"#title"</c> or <c>".row > label"</c>, that
/// names elements by what they are rather than by one authored id.
/// </summary>
public readonly record struct UISelector(string Text);
