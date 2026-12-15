using Acacia.Engine.UI;

namespace Acacia.Editor;

/// <summary>
/// The retained HTML/CSS UI of one editor surface: the document it loads from
/// the project, and the handlers that answer the actions of its elements.
/// </summary>
public class EditorGui
{
    private readonly Dictionary<string, List<Action<UIActionEvent>>> handlers = new(StringComparer.Ordinal);
    private readonly Action repaint;
    private UIPresentation? presentation;

    internal EditorGui(Action repaint)
    {
        this.repaint = repaint;
    }

    /// <summary>The project-relative path or package URI of the loaded document, or null before <see cref="Load"/>.</summary>
    internal string? DocumentPath { get; private set; }

    /// <summary>The retained presentation of the loaded document on this surface's canvas.</summary>
    /// <exception cref="InvalidOperationException">The surface is not presented yet.</exception>
    public UIPresentation Presentation =>
        presentation ?? throw new InvalidOperationException("The editor UI canvas has not been mounted yet.");

    /// <summary>Binds the presentation of this surface's canvas once the editor mounts its document.</summary>
    internal void Present(UIPresentation canvasPresentation) => presentation = canvasPresentation;

    /// <summary>Shows the HTML/CSS document at <paramref name="documentPath"/>, relative to the project root or embedded in an engine package.</summary>
    public void Load(string documentPath)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(documentPath);
        if (!IsRelativeDocumentPath(documentPath) && !IsPackageDocumentPath(documentPath))
        {
            throw new ArgumentException(
                $"Editor UI document '{documentPath}' must be a project-relative path or package://<package>/<path>, separated by '/'.",
                nameof(documentPath));
        }

        DocumentPath = documentPath;
    }

    private static bool IsRelativeDocumentPath(string path) =>
        !string.IsNullOrWhiteSpace(path)
        && !Path.IsPathRooted(path)
        && !path.Contains('\\')
        && path.Split('/').All(segment => segment is not ("" or "." or ".."));

    private static bool IsPackageDocumentPath(string path)
    {
        const string prefix = "package://";
        if (!path.StartsWith(prefix, StringComparison.Ordinal))
        {
            return false;
        }

        string asset = path[prefix.Length..];
        int separator = asset.IndexOf('/');
        return separator > 0
            && asset[..separator].All(character =>
                character is >= 'a' and <= 'z' or >= '0' and <= '9' or '-')
            && IsRelativeDocumentPath(asset[(separator + 1)..]);
    }

    /// <summary>Runs <paramref name="handler"/> for each action of the element whose authored id is <paramref name="elementId"/>.</summary>
    public void OnAction(string elementId, Action<UIActionEvent> handler)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(elementId);
        ArgumentNullException.ThrowIfNull(handler);
        if (!handlers.TryGetValue(elementId, out var list))
        {
            handlers[elementId] = list = new List<Action<UIActionEvent>>();
        }

        list.Add(handler);
    }

    /// <summary>Asks the editor to present this surface again.</summary>
    public void RequestRepaint() => repaint();

    /// <summary>Runs the handlers of the action's element in registration order; false when it has none.</summary>
    internal bool Dispatch(UIActionEvent action)
    {
        if (!handlers.TryGetValue(action.AuthoredId, out var list))
        {
            return false;
        }

        foreach (var handler in list.ToArray())
        {
            handler(action);
        }

        return true;
    }
}

/// <summary>
/// Per-instance canvas mount and action-dispatch state shared by managed editor surfaces.
/// </summary>
internal sealed class EditorSurfaceSession(EditorGui gui)
{
    private static long nextInstance;

    internal ulong Instance { get; } = (ulong)Interlocked.Increment(ref nextInstance);
    internal EditorGui Gui { get; } = gui;
    internal ulong Canvas { get; private set; }
    internal UIActionCursor? Cursor { get; private set; }

    internal void PresentAndDispatch(
        ulong canvas,
        string actionContext,
        string failureContext,
        Func<bool> isCurrent)
    {
        try
        {
            if (Canvas != canvas)
            {
                Canvas = canvas;
                Cursor = null;
                Gui.Present(
                    new UIPresentation(new Acacia.Engine.EntityRef(new Acacia.Engine.Entity { Bits = canvas })));
            }

            var actions = EditorActionReads.Unread(
                Gui.Presentation.ReadActions,
                Cursor,
                failure => EditorReports.Error($"{actionContext}: {failure}"));
            Cursor = actions.NextCursor;
            foreach (var action in actions.Events)
            {
                if (!isCurrent())
                    break;
                Gui.Dispatch(action);
            }
        }
        catch (Exception error)
        {
            EditorReports.Error($"{failureContext}: {error}");
        }
    }
}
