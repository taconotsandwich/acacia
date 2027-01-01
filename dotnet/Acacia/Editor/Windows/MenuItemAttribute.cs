namespace Acacia.Editor.Windows;

/// <summary>
/// Adds a static method to the editor menu at <see cref="Path"/>. Under
/// <c>Assets/</c> it becomes an asset action and under <c>Create/</c> a
/// create-menu entry. With <see cref="Validate"/> the method instead returns
/// whether the item of the same path can run now.
/// </summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class MenuItemAttribute : Attribute
{
    public MenuItemAttribute(string path) => Path = path;

    /// <summary>Slash-separated menu path; the last segment is the item's name.</summary>
    public string Path { get; }

    /// <summary>Sort order within the menu.</summary>
    public int Order { get; set; }

    /// <summary>
    /// The method is a <c>static bool</c> validator for the item of the same
    /// path: the item is disabled while it returns false. The editor asks
    /// again when the selection or the play state changes and after any
    /// menu command runs.
    /// </summary>
    public bool Validate { get; set; }

    /// <summary>A chord that runs the item anywhere in the editor, as in <c>Ctrl+Shift+B</c>.</summary>
    public string? Shortcut { get; set; }

    /// <summary>
    /// Optional file extensions (for example <c>.glb</c>) limiting an <c>Assets/</c> item to matching assets.
    /// </summary>
    public string[]? Extensions { get; set; }
}
