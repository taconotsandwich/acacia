using Acacia.Engine.UI;

namespace Acacia.Editor;

/// <summary>
/// Per-instance canvas mount and event-dispatch state shared by managed editor surfaces.
/// </summary>
internal sealed class EditorSurfaceSession(EditorGui gui)
{
    private static long _nextInstance;

    internal ulong Instance { get; } = (ulong)Interlocked.Increment(ref _nextInstance);
    internal EditorGui Gui { get; } = gui;
    internal ulong Canvas { get; private set; }
    internal ulong DocumentInstance { get; private set; }

    /// <summary>
    /// Names a surface in its reports: <paramref name="surface"/>, and the extension type that declared it.
    /// </summary>
    internal static string Owner(string surface, Type? declaredBy)
    {
        if (declaredBy is null)
            return surface;
        string extension = declaredBy.Assembly.GetName().Name ?? declaredBy.Assembly.FullName ?? string.Empty;
        return $"{surface} ({declaredBy.FullName ?? declaredBy.Name} in extension '{extension}')";
    }

    /// <summary>Unmounts this surface when its canvas or document is no longer mounted.</summary>
    internal void Unmount()
    {
        if (Canvas != 0 || DocumentInstance != 0)
        {
            Canvas = 0;
            DocumentInstance = 0;
            Gui.Unmount();
        }
    }

    /// <summary>
    /// Binds the surface to <paramref name="canvas"/> and runs its handlers for <paramref name="events"/> while
    /// <paramref name="isCurrent"/> holds. Binding, reading an event and each handler fail on their own: the failure
    /// is reported with <paramref name="owner"/>, and the rest of the batch still runs.
    /// </summary>
    internal void PresentAndDispatch(
        ulong canvas,
        IReadOnlyList<WireUIEvent>? events,
        string owner,
        Func<bool> isCurrent,
        ulong documentInstance
    )
    {
        if (documentInstance == 0)
        {
            Unmount();
        }
        else if (Canvas != canvas || DocumentInstance != documentInstance)
        {
            Canvas = canvas;
            DocumentInstance = documentInstance;
            Gui.Present(new Acacia.Engine.Entity(canvas), new UIDocumentInstanceId(documentInstance), owner);
        }

        if (events is null)
            return;

        foreach (var item in events)
        {
            if (!isCurrent())
                break;
            UIEvent uiEvent;
            try
            {
                uiEvent = UIEventCodec.Read(item.Wire, item.Frame, item.Sequence);
            }
            catch (Exception error)
            {
                EditorReports.Error($"{owner} could not read UI event {item.Sequence} of frame {item.Frame}: {error}");
                continue;
            }

            Gui.Dispatch(uiEvent, owner);
        }
    }
}
