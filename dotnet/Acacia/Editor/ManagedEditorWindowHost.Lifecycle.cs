using Acacia.Editor.Windows;

namespace Acacia.Editor;

internal sealed partial class ManagedEditorWindowHost
{
    internal bool UpdateWindows(double now)
    {
        var updated = false;
        foreach (var (id, open) in _openWindows.ToArray())
        {
            if (
                !open.Visible
                || !open.HasUpdate
                || !_openWindows.TryGetValue(id, out var current)
                || !ReferenceEquals(open, current)
            )
                continue;
            if (open.NextUpdate is null)
            {
                open.NextUpdate = now + open.Window.UpdateInterval.TotalMilliseconds;
                continue;
            }
            if (now < open.NextUpdate.Value)
                continue;
            updated = true;
            RunCallback(id, open.Window, window => window.Update());
            open.NextUpdate = now + open.Window.UpdateInterval.TotalMilliseconds;
        }
        return updated;
    }

    private bool OverridesUpdate(Type type)
    {
        if (!_updateOverrides.TryGetValue(type, out var updates))
        {
            var definition = type.IsGenericType ? type.GetGenericTypeDefinition() : type;
            updates =
                EditorDeclarationTable
                    .Read(definition.Assembly, null)
                    ?.UpdatingWindows.Contains(definition.FullName ?? definition.Name) == true;
            _updateOverrides.Add(type, updates);
        }
        return updates;
    }

    /// <summary>
    /// Hands the open window the asset it declared it opens; what the window throws reaches the caller.
    /// </summary>
    internal void AssetOpened(string id, string assetId, string path)
    {
        if (!_openWindows.TryGetValue(id, out var open))
            throw new ArgumentException($"Editor window '{id}' is not open.");
        open.Window.AssetOpened(assetId, path);
    }

    internal void OnEditorEvent(EditorEventKind kind)
    {
        Action<EditorWindow>? callback = kind switch
        {
            EditorEventKind.SelectionChanged => window => window.OnSelectionChanged(),
            EditorEventKind.HierarchyChanged => window => window.HierarchyChanged(),
            EditorEventKind.AssetsChanged => window => window.ProjectChanged(),
            _ => null,
        };
        if (callback is null)
            return;
        foreach (var (id, open) in _openWindows.ToArray())
        {
            if (_openWindows.TryGetValue(id, out var current) && ReferenceEquals(open, current))
                RunCallback(id, open.Window, callback);
        }
    }

    internal void SetVisibility(IReadOnlyCollection<string> visible)
    {
        var shown = visible.ToHashSet(StringComparer.Ordinal);
        foreach (var (id, open) in _openWindows.ToArray())
        {
            if (!_openWindows.TryGetValue(id, out var current) || !ReferenceEquals(open, current))
                continue;
            var isVisible = shown.Contains(id);
            if (open.Visible == isVisible)
                continue;
            open.Visible = isVisible;
            open.NextUpdate = null;
            if (!isVisible && _focusedWindow == id)
                SetFocus(id, null);
            if (_openWindows.TryGetValue(id, out current) && ReferenceEquals(open, current))
                RunCallback(
                    id,
                    open.Window,
                    isVisible ? window => window.BecameVisible() : window => window.BecameInvisible()
                );
        }
    }

    internal void SetFocus(string? previous, string? current)
    {
        if (current is null && _focusedWindow != previous)
            return;
        if (current is not null && (!_openWindows.TryGetValue(current, out var candidate) || !candidate.Visible))
            current = null;
        if (_focusedWindow == current)
            return;
        var lost = _focusedWindow;
        _focusedWindow = null;
        if (lost is not null && _openWindows.TryGetValue(lost, out var old))
            RunCallback(lost, old.Window, window => window.OnLostFocus());
        if (current is not null && _openWindows.TryGetValue(current, out var next) && next.Visible)
        {
            _focusedWindow = current;
            RunCallback(current, next.Window, window => window.OnFocus());
        }
    }

    private static void RunCallback(string id, EditorWindow window, Action<EditorWindow> callback)
    {
        try
        {
            callback(window);
        }
        catch (Exception error)
        {
            EditorReports.Error($"Acacia editor window '{id}' callback failed: {error}");
        }
    }
}
