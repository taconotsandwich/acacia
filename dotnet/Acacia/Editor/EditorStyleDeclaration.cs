namespace Acacia.Editor;

/// <summary>Write-only inline CSS declaration block of an <see cref="EditorElement"/>.</summary>
public readonly struct EditorStyleDeclaration
{
    private readonly EditorElement _element;

    internal EditorStyleDeclaration(EditorElement element) => _element = element;

    /// <summary>
    /// Set inline CSS property <paramref name="property"/> to <paramref name="value"/> (empty removes it).
    /// </summary>
    public void SetProperty(string property, string value) => _ = _element.Current().Style.SetProperty(property, value);

    /// <summary>Remove inline CSS property <paramref name="property"/>.</summary>
    public void RemoveProperty(string property) => _ = _element.Current().Style.RemoveProperty(property);
}
