namespace Acacia.Editor;

/// <summary>
/// Write-only CSS class token list of an <see cref="EditorElement"/>. A write returns whether
/// the editor took it to apply this frame.
/// </summary>
public sealed class EditorClassList
{
    private readonly EditorElement _element;

    internal EditorClassList(EditorElement element) => _element = element;

    /// <summary>Add CSS class <paramref name="token"/> if absent.</summary>
    public bool Add(string token) => _element.Current().ClassList.Add(token);

    /// <summary>Remove CSS class <paramref name="token"/> if present.</summary>
    public bool Remove(string token) => _element.Current().ClassList.Remove(token);

    /// <summary>Add or remove CSS class <paramref name="token"/>.</summary>
    public bool Set(string token, bool enabled) => enabled ? Add(token) : Remove(token);

    /// <summary>Replace <paramref name="oldToken"/> with <paramref name="newToken"/> when present.</summary>
    public bool Replace(string oldToken, string newToken) => _element.Current().ClassList.Replace(oldToken, newToken);
}
