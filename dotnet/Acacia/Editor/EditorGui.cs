using Acacia.Engine.UI;

namespace Acacia.Editor;

/// <summary>
/// The retained HTML/CSS UI of one editor surface: the document it loads from
/// the project, and the handlers that answer the actions of its elements.
/// </summary>
public class EditorGui
{
    private readonly Dictionary<string, List<Action<UiActionEvent>>> handlers = new(StringComparer.Ordinal);
    private readonly Action repaint;
    private UiPresentation? presentation;

    internal EditorGui(Action repaint)
    {
        this.repaint = repaint;
    }

    /// <summary>The project-relative path of the loaded document, or null before <see cref="Load"/>.</summary>
    internal string? DocumentPath { get; private set; }

    /// <summary>The retained presentation of the loaded document on this surface's canvas.</summary>
    /// <exception cref="InvalidOperationException">The surface is not presented yet.</exception>
    public UiPresentation Presentation =>
        presentation ?? throw new InvalidOperationException("The editor UI canvas has not been mounted yet.");

    /// <summary>Binds the presentation of this surface's canvas once the editor mounts its document.</summary>
    internal void Present(UiPresentation canvasPresentation) => presentation = canvasPresentation;

    /// <summary>Shows the HTML/CSS document at <paramref name="documentPath"/>, relative to the project root.</summary>
    public void Load(string documentPath)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(documentPath);
        if (Path.IsPathRooted(documentPath)
            || documentPath.Contains('\\')
            || documentPath.Split('/').Any(segment => segment is "" or "." or ".."))
        {
            throw new ArgumentException(
                $"Editor UI document '{documentPath}' must be a project-relative path separated by '/'.",
                nameof(documentPath));
        }

        DocumentPath = documentPath;
    }

    /// <summary>Runs <paramref name="handler"/> for each action of the element whose authored id is <paramref name="elementId"/>.</summary>
    public void OnAction(string elementId, Action<UiActionEvent> handler)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(elementId);
        ArgumentNullException.ThrowIfNull(handler);
        if (!handlers.TryGetValue(elementId, out var list))
        {
            handlers[elementId] = list = new List<Action<UiActionEvent>>();
        }

        list.Add(handler);
    }

    /// <summary>Asks the editor to present this surface again.</summary>
    public void RequestRepaint() => repaint();

    /// <summary>Runs the handlers of the action's element in registration order; false when it has none.</summary>
    internal bool Dispatch(UiActionEvent action)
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
