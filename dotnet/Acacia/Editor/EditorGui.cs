using Acacia.Engine.UI;

namespace Acacia.Editor;

/// <summary>
/// The retained HTML/CSS UI of one editor surface: the document it loads from
/// the project, and the handlers that answer the actions of its elements.
/// </summary>
public class EditorGui
{
    private readonly Dictionary<string, List<Action<UIEvent>>> _handlers = new(StringComparer.Ordinal);
    private readonly Action _repaint;
    private UIPresentation? _presentation;

    internal EditorGui(Action repaint)
    {
        _repaint = repaint;
    }

    /// <summary>Raised when this surface binds to a mounted canvas presentation.</summary>
    internal event Action? Presented;

    /// <summary>
    /// The project-relative path or package URI of the loaded document, or null before <see cref="Load"/>.
    /// </summary>
    internal string? DocumentPath { get; private set; }

    /// <summary>Whether this surface is bound to a mounted canvas presentation.</summary>
    internal bool IsPresented => _presentation is not null;

    /// <summary>The retained presentation of the loaded document on this surface's canvas.</summary>
    /// <exception cref="InvalidOperationException">The surface is not presented yet.</exception>
    public UIPresentation Presentation =>
        _presentation ?? throw new InvalidOperationException("The editor UI canvas has not been mounted yet.");

    /// <summary>Binds the presentation of this surface's canvas once the editor mounts its document.</summary>
    internal void Present(UIPresentation canvasPresentation)
    {
        _presentation = canvasPresentation;
        Presented?.Invoke();
    }

    /// <summary>
    /// Shows the HTML/CSS document at <paramref name="documentPath"/>, relative to the project root or embedded in an
    /// engine package.
    /// </summary>
    public void Load(string documentPath)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(documentPath);
        if (!IsRelativeDocumentPath(documentPath) && !IsPackageDocumentPath(documentPath))
        {
            throw new ArgumentException(
                $"Editor UI document '{documentPath}' must be a project-relative path or package://<package>/<path>, "
                    + "separated by '/'.",
                nameof(documentPath)
            );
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
            && asset[..separator].All(character => character is >= 'a' and <= 'z' or >= '0' and <= '9' or '-')
            && IsRelativeDocumentPath(asset[(separator + 1)..]);
    }

    /// <summary>
    /// Runs <paramref name="handler"/> for each UI event of the element whose authored id is
    /// <paramref name="elementId"/>.
    /// </summary>
    public void OnAction(string elementId, Action<UIEvent> handler)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(elementId);
        ArgumentNullException.ThrowIfNull(handler);
        if (!_handlers.TryGetValue(elementId, out var list))
        {
            _handlers[elementId] = list = new List<Action<UIEvent>>();
        }

        list.Add(handler);
    }

    /// <summary>Asks the editor to present this surface again.</summary>
    public void RequestRepaint() => _repaint();

    /// <summary>Runs the handlers of the event's element in registration order; false when it has none.</summary>
    internal bool Dispatch(UIEvent uiEvent)
    {
        if (!_handlers.TryGetValue(uiEvent.AuthoredId, out var list))
        {
            return false;
        }

        foreach (var handler in list.ToArray())
        {
            handler(uiEvent);
        }

        return true;
    }
}
