using Acacia.Editor.Settings;

namespace Acacia.Editor;

/// <summary>
/// The settings pages of one editor session and the one Project Settings
/// shows. A page is created the first time it is shown and kept for the
/// session; each showing builds a new GUI for it, and leaving it runs its
/// <c>OnDeactivate</c> and drops that GUI.
/// </summary>
internal sealed class ManagedEditorSettingsPageHost
{
    private readonly Action _onWrite;
    private readonly Dictionary<string, Func<SettingsPage>> _factories = new(StringComparer.Ordinal);
    private readonly Dictionary<string, SettingsPage> _pages = new(StringComparer.Ordinal);
    private ShownPage? _shown;

    /// <summary>
    /// The pages of <paramref name="entries"/>; the first one declared under a path is the one shown.
    /// </summary>
    internal ManagedEditorSettingsPageHost(IEnumerable<SettingsPageEntry> entries, Action onWrite)
    {
        _onWrite = onWrite ?? throw new ArgumentNullException(nameof(onWrite));
        foreach (var entry in entries)
        {
            _factories.TryAdd(entry.Descriptor.Path, entry.Create);
        }
    }

    /// <summary>
    /// Show the page declared under <paramref name="path"/>, or no page for
    /// null, deactivating the page shown before. A page whose factory or
    /// <c>CreateGui</c> throws is not shown, deactivated if it was created,
    /// and named with its exception in the exception thrown.
    /// </summary>
    internal void Show(string? path)
    {
        if (_shown?.Path == path)
        {
            return;
        }

        if (path is not null && !_factories.ContainsKey(path))
        {
            throw new ArgumentException($"No settings page is declared under '{path}'.", nameof(path));
        }

        var failures = new List<string>();
        Leave(failures);
        if (path is not null)
        {
            Enter(path, failures);
        }

        ThrowIfFailed(failures);
    }

    /// <summary>Deactivate the shown page, if any.</summary>
    internal void Close()
    {
        var failures = new List<string>();
        Leave(failures);
        ThrowIfFailed(failures);
    }

    /// <summary>The shown page and what its GUI presents, or null when none is shown.</summary>
    internal SettingsPageState? Snapshot() =>
        _shown is { } entry
            ? new SettingsPageState(entry.Path, entry.Gui.DocumentPath, entry.Repaints, entry.Instance)
            : null;

    /// <summary>
    /// Bind the shown page's GUI to the canvas the editor mounted for showing
    /// <paramref name="instance"/>, and run its handlers for the actions that
    /// canvas raised since the last call. A canvas mounted for an earlier
    /// showing is ignored.
    /// </summary>
    internal void Present(
        ulong instance,
        ulong canvas,
        IReadOnlyList<WireUIEvent>? events,
        ulong documentInstance
    )
    {
        if (_shown is not { } entry)
        {
            return;
        }

        if (instance == 0)
        {
            entry.Session.Unmount();
            return;
        }

        if (entry.Instance != instance)
        {
            return;
        }

        entry.Session.PresentAndDispatch(
            canvas,
            events,
            EditorSurfaceSession.Owner($"Acacia editor settings page '{entry.Path}'", entry.Page.GetType()),
            () => ReferenceEquals(_shown, entry),
            documentInstance
        );
    }

    private void Enter(string path, List<string> failures)
    {
        SettingsPage? page = null;
        try
        {
            if (!_pages.TryGetValue(path, out page))
            {
                page = _factories[path]() ?? throw new InvalidOperationException("its factory returned null");
                _pages[path] = page;
            }

            var entry = new ShownPage(path, page, _onWrite);
            page.BuildGui(entry.Gui);
            _shown = entry;
        }
        catch (Exception error)
        {
            failures.Add($"Settings page '{path}' could not be shown: {error}");
            if (page is not null)
            {
                Deactivate(path, page, failures);
            }
        }
    }

    private void Leave(List<string> failures)
    {
        if (_shown is not { } entry)
        {
            return;
        }

        _shown = null;
        Deactivate(entry.Path, entry.Page, failures);
    }

    private static void Deactivate(string path, SettingsPage page, List<string> failures)
    {
        try
        {
            page.Deactivate();
        }
        catch (Exception error)
        {
            failures.Add($"Settings page '{path}' failed while deactivated: {error}");
        }
    }

    private static void ThrowIfFailed(List<string> failures)
    {
        if (failures.Count > 0)
        {
            throw new InvalidOperationException(string.Join(Environment.NewLine, failures));
        }
    }

    private sealed class ShownPage
    {
        public ShownPage(string path, SettingsPage page, Action onWrite)
        {
            Path = path;
            Page = page;
            Session = new EditorSurfaceSession(
                new EditorGui(
                    () =>
                    {
                        Repaints++;
                        onWrite();
                    },
                    onWrite
                )
            );
        }

        public string Path { get; }
        public SettingsPage Page { get; }
        public EditorSurfaceSession Session { get; }
        public ulong Instance => Session.Instance;
        public EditorGui Gui => Session.Gui;
        public ulong Repaints { get; private set; }
    }
}
