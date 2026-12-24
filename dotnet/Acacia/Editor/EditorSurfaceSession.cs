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

    /// <summary>
    /// Binds the surface to <paramref name="canvas"/> and runs its handlers for <paramref name="events"/> while
    /// <paramref name="isCurrent"/> holds. Binding, reading an event and each handler fail on their own: the failure
    /// is reported with <paramref name="owner"/>, and the rest of the batch still runs.
    /// </summary>
    internal void PresentAndDispatch(
        ulong canvas,
        IReadOnlyList<WireUIEvent>? events,
        string owner,
        Func<bool> isCurrent
    )
    {
        if (Canvas != canvas)
        {
            Canvas = canvas;
            try
            {
                Gui.Present(new Document(new Acacia.Engine.Entity(canvas)));
            }
            catch (Exception error)
            {
                EditorReports.Error($"{owner} failed to present: {error}");
            }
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
