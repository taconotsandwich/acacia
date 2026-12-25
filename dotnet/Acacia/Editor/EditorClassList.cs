namespace Acacia.Editor;

/// <summary>Write-only CSS class token list of an <see cref="EditorElement"/>.</summary>
public readonly struct EditorClassList
{
    private readonly EditorElement _element;

    internal EditorClassList(EditorElement element) => _element = element;

    /// <summary>Add CSS class <paramref name="token"/> if absent.</summary>
    public void Add(string token) => _ = _element.Current().ClassList.Add(token);

    /// <summary>Remove CSS class <paramref name="token"/> if present.</summary>
    public void Remove(string token) => _ = _element.Current().ClassList.Remove(token);

    /// <summary>Add or remove CSS class <paramref name="token"/>.</summary>
    public void Set(string token, bool enabled) => _ = _element.Current().ClassList.Toggle(token, force: enabled);

    /// <summary>Replace <paramref name="oldToken"/> with <paramref name="newToken"/> when present.</summary>
    public void Replace(string oldToken, string newToken) =>
        _ = _element.Current().ClassList.Replace(oldToken, newToken);
}
