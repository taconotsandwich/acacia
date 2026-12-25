using Acacia.Engine;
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
    private readonly Action _onWrite;
    private EditorDocument? _document;
    private long _mountGeneration;

    internal EditorGui(Action repaint, Action onWrite)
    {
        _repaint = repaint ?? throw new ArgumentNullException(nameof(repaint));
        _onWrite = onWrite ?? throw new ArgumentNullException(nameof(onWrite));
    }

    /// <summary>Raised when this surface binds to a mounted canvas document.</summary>
    public event Action<EditorDocument>? Mounted;

    /// <summary>
    /// The project-relative path or package URI of the loaded document, or null before <see cref="Load"/>.
    /// </summary>
    internal string? DocumentPath { get; private set; }

    /// <summary>Whether this surface is bound to a mounted canvas document.</summary>
    public bool IsMounted => _document is { IsMounted: true };

    /// <summary>The DOM document of this surface's mounted canvas.</summary>
    /// <exception cref="InvalidOperationException">The surface is not mounted yet.</exception>
    public EditorDocument Document =>
        _document ?? throw new InvalidOperationException("The editor UI canvas has not been mounted yet.");

    internal bool IsCurrent(long generation) => _mountGeneration == generation;

    internal void EnsureCurrent(long generation)
    {
        if (_mountGeneration != generation)
            throw new InvalidOperationException("The editor UI document has been remounted.");
    }

    /// <summary>Clears the current mounted document and retires earlier document handles.</summary>
    internal void Unmount()
    {
        _mountGeneration++;
        _document = null;
    }

    /// <summary>
    /// Binds the document of this surface's canvas once the editor mounts its document. Each
    /// <see cref="Mounted"/> handler fails on its own, reported with <paramref name="owner"/>, so
    /// remaining handlers still run.
    /// </summary>
    internal EditorDocument Present(Entity canvas, UIDocumentInstanceId documentInstance, string owner)
    {
        long generation = ++_mountGeneration;
        var canvasDocument = new EditorDocument(this, canvas, generation, documentInstance);
        _document = canvasDocument;
        var mounted = Mounted;
        if (mounted is null)
            return canvasDocument;

        foreach (var listener in mounted.GetInvocationList())
        {
            try
            {
                ((Action<EditorDocument>)listener)(canvasDocument);
            }
            catch (Exception error)
            {
                EditorReports.Error($"{owner} failed to handle Mounted: {error}");
            }
        }

        return canvasDocument;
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
        _onWrite();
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

    /// <summary>
    /// Runs the handlers of the event's element in registration order; false when it has none. A handler that throws
    /// is reported as a failure of <paramref name="owner"/>, and the handlers after it still run.
    /// </summary>
    internal bool Dispatch(UIEvent uiEvent, string owner)
    {
        if (!_handlers.TryGetValue(uiEvent.AuthoredId, out var list))
        {
            return false;
        }

        foreach (var handler in list.ToArray())
        {
            try
            {
                handler(uiEvent);
            }
            catch (Exception error)
            {
                EditorReports.Error(
                    $"{owner} failed to handle the '{uiEvent.EventType}' event of '{uiEvent.AuthoredId}': {error}"
                );
            }
        }

        return true;
    }
}
