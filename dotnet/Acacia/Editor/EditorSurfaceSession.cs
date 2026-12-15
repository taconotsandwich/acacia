using Acacia.Engine.UI;

namespace Acacia.Editor;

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
