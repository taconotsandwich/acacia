using Acacia.Editor.Settings;
using Acacia.Engine.UI;

namespace Acacia.Editor;

/// <summary>
/// The settings pages of one editor session and the one Project Settings
/// shows. A page is created the first time it is shown and kept for the
/// session; each showing builds a new GUI for it, and leaving it runs its
/// <c>OnDeactivate</c> and drops that GUI.
/// </summary>
internal sealed class ManagedEditorSettingsPageHost
{
    private static long nextInstance;

    private readonly Dictionary<string, Func<SettingsPage>> factories = new(StringComparer.Ordinal);
    private readonly Dictionary<string, SettingsPage> pages = new(StringComparer.Ordinal);
    private ShownPage? shown;

    /// <summary>The pages of <paramref name="entries"/>; the first one declared under a path is the one shown.</summary>
    internal ManagedEditorSettingsPageHost(IEnumerable<SettingsPageEntry> entries)
    {
        foreach (var entry in entries)
        {
            factories.TryAdd(entry.Descriptor.Path, entry.Create);
        }
    }

    /// <summary>
    /// Show the page declared under <paramref name="path"/>, or no page for
    /// null, deactivating the page shown before. A page whose factory or
    /// <c>CreateGUI</c> throws is not shown, deactivated if it was created,
    /// and named in the exception thrown.
    /// </summary>
    internal void Show(string? path)
    {
        if (shown?.Path == path)
        {
            return;
        }

        if (path is not null && !factories.ContainsKey(path))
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
        shown is { } entry
            ? new SettingsPageState(entry.Path, entry.Gui.DocumentPath, entry.Repaints, entry.Instance)
            : null;

    /// <summary>
    /// Bind the shown page's GUI to the canvas the editor mounted for showing
    /// <paramref name="instance"/>, and run its handlers for the actions that
    /// canvas raised since the last call. A canvas mounted for an earlier
    /// showing is ignored.
    /// </summary>
    internal void Present(ulong instance, ulong canvas)
    {
        if (shown is not { } entry || entry.Instance != instance)
        {
            return;
        }

        try
        {
            if (entry.Canvas != canvas)
            {
                entry.Canvas = canvas;
                entry.Cursor = null;
                entry.Gui.Present(new UiPresentation(new Acacia.Engine.EntityRef(new Acacia.Engine.Entity { Bits = canvas })));
            }

            var actions = EditorActionReads.Unread(
                entry.Gui.Presentation.ReadActions,
                entry.Cursor,
                failure => EditorReports.Error($"Acacia editor settings page '{entry.Path}': {failure}"));
            entry.Cursor = actions.NextCursor;
            foreach (var action in actions.Events)
            {
                if (!ReferenceEquals(shown, entry))
                    break;
                entry.Gui.Dispatch(action);
            }
        }
        catch (Exception error)
        {
            EditorReports.Error($"Acacia editor settings page '{entry.Path}' presentation failed: {error}");
        }
    }

    private void Enter(string path, List<string> failures)
    {
        SettingsPage? page = null;
        try
        {
            if (!pages.TryGetValue(path, out page))
            {
                page = factories[path]() ?? throw new InvalidOperationException("its factory returned null");
                pages[path] = page;
            }

            var entry = new ShownPage(path, page);
            page.BuildGUI(entry.Gui);
            shown = entry;
        }
        catch (Exception error)
        {
            failures.Add($"Settings page '{path}' could not be shown: {error.Message}");
            if (page is not null)
            {
                Deactivate(path, page, failures);
            }
        }
    }

    private void Leave(List<string> failures)
    {
        if (shown is not { } entry)
        {
            return;
        }

        shown = null;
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
            failures.Add($"Settings page '{path}' failed while deactivated: {error.Message}");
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
        public ShownPage(string path, SettingsPage page)
        {
            Path = path;
            Page = page;
            Gui = new EditorGui(() => Repaints++);
        }

        public string Path { get; }
        public SettingsPage Page { get; }
        public ulong Instance { get; } = (ulong)Interlocked.Increment(ref nextInstance);
        public EditorGui Gui { get; }
        public ulong Canvas { get; set; }

        /// <summary>Where the page stopped reading its canvas's actions; null before its first read.</summary>
        public UiActionCursor? Cursor { get; set; }
        public ulong Repaints { get; private set; }
    }
}

/// <summary>
/// The settings page Project Settings shows, as the editor host reads it: the
/// document its GUI presents, the repaints it asked for and which showing it is.
/// </summary>
internal sealed record SettingsPageState(string Path, string? Document, ulong Repaints, ulong Instance);
