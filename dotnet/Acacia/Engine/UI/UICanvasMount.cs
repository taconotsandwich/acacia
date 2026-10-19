namespace Acacia.Engine.UI;

/// <summary>
/// Where a <see cref="UICanvas"/> is drawn inside another: the host canvas's
/// entity, and the element of it whose content box the mounted canvas fills.
/// </summary>
public readonly record struct UICanvasMount(EntityRef Host, UiElementId Element);

public sealed partial class UICanvas
{
    /// <summary>
    /// The element of another canvas this canvas is drawn in, or <c>null</c>
    /// when it is drawn on its own window.
    /// </summary>
    /// <remarks>
    /// A mounted canvas is laid out in the element's content box and follows
    /// it as the host lays out, scrolls and resizes. It is drawn inside the
    /// host, clipped to that box, and takes the pointer, wheel, focus and
    /// keys the host routes to it there. Whatever the host draws over the
    /// element, its popups and menus included, stays over the mounted canvas
    /// and takes input first. The mounted canvas's own popups, menus and
    /// tooltips are the window's: they are placed against the window, drawn
    /// over everything the host draws and take input wherever they are.
    /// Where canvases mounted at one element, or at elements one inside
    /// another, overlap, the one drawn over the others takes the pointer; one
    /// mounted at an element is drawn over those mounted inside it. Tab moves
    /// focus into the canvas where its element is in the host's order, after
    /// what the element holds, and on out to what the host wrote next.
    /// While mounted, the canvas is drawn on its host's window rather than
    /// <see cref="TargetWindow"/>.
    /// </remarks>
    /// <exception cref="ArgumentException">
    /// The mount names no element, its host is not a live canvas, or its host
    /// is this canvas or is drawn inside it, which would draw the canvas inside
    /// itself. The canvas keeps the mount it had.
    /// </exception>
    public UICanvasMount? Mount
    {
        get
        {
            EntityGuards.EnsureAlive(Entity.Inner);
            FfiUiCanvasMount data;
            unsafe
            {
                ThrowIfFailed(
                    NativeMethods.acacia_ui_canvas_mount_get(Entity.Inner, (nint)(&data)),
                    "Failed to read UICanvas mount");
            }
            if (data.Host == 0)
                return null;
            var host = new Entity { Bits = data.Host };
            EntityGuards.EnsureAlive(host);
            return new UICanvasMount(
                new EntityRef(host),
                new UiElementId(data.ElementSlot, data.ElementGeneration));
        }
        set
        {
            FfiUiCanvasMount data = default;
            if (value is { } mount)
            {
                if (mount.Element.IsNone)
                    throw new ArgumentException("A UICanvas mount must name an element.", nameof(value));
                EntityGuards.EnsureAlive(mount.Host.Inner);
                data.Host = mount.Host.Inner.Bits;
                data.ElementSlot = mount.Element.Slot;
                data.ElementGeneration = mount.Element.Generation;
            }
            EntityGuards.EnsureAlive(Entity.Inner);
            StatusCode status;
            unsafe
            {
                status = NativeMethods.acacia_ui_canvas_mount_set(Entity.Inner, (nint)(&data));
            }
            if (status == StatusCode.InvalidArgument)
                throw new ArgumentException(
                    NativeErrors.Describe("A UICanvas cannot be mounted there", status), nameof(value));
            ThrowIfFailed(status, "Failed to write UICanvas mount");
        }
    }
}
