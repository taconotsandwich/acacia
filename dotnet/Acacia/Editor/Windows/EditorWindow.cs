using System.Numerics;

namespace Acacia.Editor.Windows;

/// <summary>Base class for C# editor windows rendered by the editor declaration UI.</summary>
public abstract class EditorWindow
{
    private TimeSpan _updateInterval = TimeSpan.FromMilliseconds(100);

    public string Title { get; protected set; } = string.Empty;

    public Vector2 MinSize { get; protected set; } = new(240.0f, 120.0f);

    public Vector2 MaxSize { get; protected set; } = new(float.PositiveInfinity, float.PositiveInfinity);

    public bool HasUnsavedChanges { get; protected set; }

    public TimeSpan UpdateInterval
    {
        get => _updateInterval;
        set =>
            _updateInterval =
                value > TimeSpan.Zero
                    ? value
                    : throw new ArgumentOutOfRangeException(nameof(value), "Window update intervals must be positive.");
    }

    public virtual void OnEnable() { }

    public virtual void OnDisable() { }

    /// <summary>
    /// Builds the window's UI after <see cref="OnEnable"/>, through the window's <paramref name="gui"/>.
    /// </summary>
    protected virtual void CreateGui(EditorGui gui) { }

    internal void BuildGui(EditorGui gui) => CreateGui(gui);

    protected virtual void OnUpdate() { }

    internal void Update() => OnUpdate();

    public virtual void OnFocus() { }

    public virtual void OnLostFocus() { }

    protected virtual void OnSelectionChanged() { }

    protected virtual void OnHierarchyChanged() { }

    protected virtual void OnProjectChanged() { }

    protected virtual void OnBecameVisible() { }

    protected virtual void OnBecameInvisible() { }

    /// <summary>
    /// The asset browser opened an asset this window declares in
    /// <see cref="EditorWindowDescriptor.Opens"/>: its id and its
    /// project-relative path. A window opened for the asset has run
    /// <see cref="CreateGui"/>, but its document is not mounted yet.
    /// </summary>
    protected virtual void OnAssetOpened(string assetId, string path) { }

    internal void SelectionChanged() => OnSelectionChanged();

    internal void HierarchyChanged() => OnHierarchyChanged();

    internal void ProjectChanged() => OnProjectChanged();

    internal void BecameVisible() => OnBecameVisible();

    internal void BecameInvisible() => OnBecameInvisible();

    internal void AssetOpened(string assetId, string path) => OnAssetOpened(assetId, path);

    public void Repaint() => EditorApi.Invoke(RouteIds.EDITOR_WINDOW_WINDOWS_REPAINT, EditorApi.Arg("window", this));

    public void Close() => EditorApi.Invoke(RouteIds.EDITOR_WINDOW_WINDOWS_CLOSE, EditorApi.Arg("window", this));

    protected virtual string SaveChangesMessage => "Save your changes before closing?";

    protected virtual void SaveChanges() => HasUnsavedChanges = false;

    protected virtual void DiscardChanges() => HasUnsavedChanges = false;

    protected virtual void OnClosed() { }

    internal string CloseMessage => SaveChangesMessage;

    internal void Save() => SaveChanges();

    internal void Discard() => DiscardChanges();

    internal void Closed() => OnClosed();

    internal void MarkUnsaved() => HasUnsavedChanges = true;
}
