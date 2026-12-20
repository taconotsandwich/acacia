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

    internal void PresentAndDispatch(
        ulong canvas,
        IReadOnlyList<WireUIEvent>? events,
        string failureContext,
        Func<bool> isCurrent
    )
    {
        try
        {
            if (Canvas != canvas)
            {
                Canvas = canvas;
                Gui.Present(new UIPresentation(new Acacia.Engine.Entity(canvas)));
            }

            if (events is null || events.Count == 0)
                return;

            foreach (var item in events)
            {
                if (!isCurrent())
                    break;
                UIEvent uiEvent = UIWire.ReadEngineUIEvent(item.Wire, item.Frame, item.Sequence);
                Gui.Dispatch(uiEvent);
            }
        }
        catch (Exception error)
        {
            EditorReports.Error($"{failureContext}: {error}");
        }
    }
}
