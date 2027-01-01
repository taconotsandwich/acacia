using System.Numerics;
using Acacia.Engine;

namespace Acacia.Editor.Windows;

/// <summary>Base class for C# editor windows rendered by the editor declaration UI.</summary>
public abstract class EditorWindow
{
    private string _title = string.Empty;
    private Vector2 _minSize = new(240.0f, 120.0f);
    private Vector2 _maxSize = new(float.PositiveInfinity, float.PositiveInfinity);
    private bool _hasUnsavedChanges;
    private TimeSpan _updateInterval = TimeSpan.FromMilliseconds(100);
    private Baseline? _constructedBaseline;
    private Action? _onWrite;

    public string Title
    {
        get => _title;
        protected set
        {
            string next = value ?? string.Empty;
            if (string.Equals(_title, next, StringComparison.Ordinal))
                return;
            _title = next;
            _onWrite?.Invoke();
        }
    }

    public Vector2 MinSize
    {
        get => _minSize;
        protected set
        {
            if (SameVector(_minSize, value))
                return;
            _minSize = value;
            _onWrite?.Invoke();
        }
    }

    public Vector2 MaxSize
    {
        get => _maxSize;
        protected set
        {
            if (SameVector(_maxSize, value))
                return;
            _maxSize = value;
            _onWrite?.Invoke();
        }
    }

    public bool HasUnsavedChanges
    {
        get => _hasUnsavedChanges;
        protected set
        {
            if (_hasUnsavedChanges == value)
                return;
            _hasUnsavedChanges = value;
            _onWrite?.Invoke();
        }
    }

    public TimeSpan UpdateInterval
    {
        get => _updateInterval;
        protected set =>
            _updateInterval =
                value > TimeSpan.Zero
                    ? value
                    : throw new ArgumentOutOfRangeException(nameof(value), "Window update intervals must be positive.");
    }

    internal void BindWriteNotification(Action? onWrite) => _onWrite = onWrite;

    internal void RecordConstructedBaseline() =>
        _constructedBaseline ??= new Baseline(_title, _minSize, _maxSize, _hasUnsavedChanges, _updateInterval);

    internal Baseline ConstructedBaseline => _constructedBaseline ?? Baseline.Default;

    internal void RestoreBaseProperties(
        string? title,
        Vector2? minSize,
        Vector2? maxSize,
        bool? hasUnsavedChanges,
        TimeSpan? updateInterval
    )
    {
        if (title is not null)
            _title = title;
        if (minSize is { } min)
            _minSize = min;
        if (maxSize is { } max)
            _maxSize = max;
        if (hasUnsavedChanges is { } unsaved)
            _hasUnsavedChanges = unsaved;
        if (updateInterval is { } interval)
            UpdateInterval = interval;
    }

    internal static bool SameVector(Vector2 left, Vector2 right) => left.X.Equals(right.X) && left.Y.Equals(right.Y);

    protected virtual void OnEnable() { }

    protected virtual void OnDisable() { }

    /// <summary>
    /// Builds the window's UI after <see cref="OnEnable"/>, through the window's <paramref name="gui"/>.
    /// </summary>
    protected virtual void CreateGui(EditorGui gui) { }

    internal void BuildGui(EditorGui gui) => CreateGui(gui);

    protected virtual void OnUpdate() { }

    internal void Update() => OnUpdate();

    protected virtual void OnFocus() { }

    protected virtual void OnLostFocus() { }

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
    protected virtual void OnAssetOpened(AssetId asset, string path) { }

    internal void CallEnable() => OnEnable();

    internal void CallDisable() => OnDisable();

    internal void CallFocus() => OnFocus();

    internal void CallLostFocus() => OnLostFocus();

    internal void SelectionChanged() => OnSelectionChanged();

    internal void HierarchyChanged() => OnHierarchyChanged();

    internal void ProjectChanged() => OnProjectChanged();

    internal void BecameVisible() => OnBecameVisible();

    internal void BecameInvisible() => OnBecameInvisible();

    internal void AssetOpened(AssetId asset, string path) => OnAssetOpened(asset, path);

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

    internal readonly record struct Baseline(
        string Title,
        Vector2 MinSize,
        Vector2 MaxSize,
        bool HasUnsavedChanges,
        TimeSpan UpdateInterval
    )
    {
        public static readonly Baseline Default = new(
            string.Empty,
            new Vector2(240.0f, 120.0f),
            new Vector2(float.PositiveInfinity, float.PositiveInfinity),
            false,
            TimeSpan.FromMilliseconds(100)
        );
    }
}
