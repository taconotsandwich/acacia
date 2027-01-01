namespace Acacia.Editor;

/// <summary>
/// Write-only inline CSS declaration block of an <see cref="EditorElement"/>. A write returns whether
/// the editor took it to apply this frame.
/// </summary>
public sealed class EditorStyleDeclaration
{
    private readonly EditorElement _element;

    internal EditorStyleDeclaration(EditorElement element) => _element = element;

    /// <summary>
    /// Set inline CSS property <paramref name="property"/> to <paramref name="value"/> (empty removes it).
    /// </summary>
    public bool SetProperty(string property, string value) => _element.Current().Style.SetProperty(property, value);

    /// <summary>Remove inline CSS property <paramref name="property"/>.</summary>
    public bool RemoveProperty(string property) => _element.Current().Style.WriteRemoval(property);
}
