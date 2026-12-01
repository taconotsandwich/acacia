using System.Text;

namespace Acacia.Engine.UI;

/// <summary>
/// Configuration for pushing or replacing a screen on <see cref="UIScreenStack"/>.
/// </summary>
public sealed class UIScreenDescriptor
{
    public UIScreenDescriptor(EntityRef canvas)
    {
        Canvas = canvas;
    }

    public EntityRef Canvas { get; set; }
    public bool Modal { get; set; } = true;
    public bool CancelPops { get; set; } = true;
    public string? ContextMap { get; set; }
    public int Priority { get; set; }
    public string? Name { get; set; }
    public bool ManageVisibility { get; set; }
}

/// <summary>
/// Summary of the topmost screen currently active on a window's <see cref="UIScreenStack"/>.
/// </summary>
public readonly record struct UIScreenEntryRef(ulong Id, EntityRef Canvas);

/// <summary>
/// Per-window screen navigation stack built over the engine input context stack.
/// </summary>
public static class UIScreenStack
{
    /// <summary>
    /// Push a screen onto its canvas's window stack, saving underlying focus and seating initial focus.
    /// </summary>
    public static ulong PushScreen(UIScreenDescriptor descriptor) => PushOrReplace(descriptor, replace: false);

    /// <summary>
    /// Replace the topmost screen on its canvas's window stack (or push if empty).
    /// </summary>
    public static ulong ReplaceScreen(UIScreenDescriptor descriptor) => PushOrReplace(descriptor, replace: true);

    /// <summary>
    /// Pop the topmost screen from <paramref name="window"/> and restore underlying focus.
    /// </summary>
    public static bool PopScreen(WindowId? window = null)
    {
        ulong windowId = (window ?? WindowId.Primary).Value;
        byte popped;
        unsafe
        {
            ThrowIfFailed(
                NativeMethods.acacia_ui_screen_pop(windowId, (nint)(&popped)),
                "Failed to pop UI screen");
        }
        return popped != 0;
    }

    /// <summary>
    /// Return the number of screens currently on <paramref name="window"/>.
    /// </summary>
    public static int Depth(WindowId? window = null)
    {
        ulong windowId = (window ?? WindowId.Primary).Value;
        int depth;
        unsafe
        {
            ThrowIfFailed(
                NativeMethods.acacia_ui_screen_depth(windowId, (nint)(&depth)),
                "Failed to read UI screen stack depth");
        }
        return depth;
    }

    /// <summary>
    /// Return the topmost screen entry reference on <paramref name="window"/>, or <c>null</c> when empty.
    /// </summary>
    public static UIScreenEntryRef? Top(WindowId? window = null)
    {
        ulong windowId = (window ?? WindowId.Primary).Value;
        ulong canvasBits;
        ulong screenId;
        unsafe
        {
            ThrowIfFailed(
                NativeMethods.acacia_ui_screen_top(windowId, (nint)(&canvasBits), (nint)(&screenId)),
                "Failed to read top UI screen");
        }
        if (canvasBits == 0 || screenId == 0)
            return null;
        var entity = new Entity { Bits = canvasBits };
        EntityGuards.EnsureAlive(entity);
        return new UIScreenEntryRef(screenId, new EntityRef(entity));
    }

    private static ulong PushOrReplace(UIScreenDescriptor descriptor, bool replace)
    {
        ArgumentNullException.ThrowIfNull(descriptor);
        EntityGuards.EnsureAlive(descriptor.Canvas.Inner);

        byte[]? mapBytes = string.IsNullOrEmpty(descriptor.ContextMap)
            ? null
            : Encoding.UTF8.GetBytes(descriptor.ContextMap);
        byte[]? nameBytes = string.IsNullOrEmpty(descriptor.Name)
            ? null
            : Encoding.UTF8.GetBytes(descriptor.Name);

        ulong screenId;
        unsafe
        {
            fixed (byte* mapPtr = mapBytes)
            fixed (byte* namePtr = nameBytes)
            {
                byte modal = descriptor.Modal ? (byte)1 : (byte)0;
                byte cancelPops = descriptor.CancelPops ? (byte)1 : (byte)0;
                byte manageVisibility = descriptor.ManageVisibility ? (byte)1 : (byte)0;
                StatusCode status = replace
                    ? NativeMethods.acacia_ui_screen_replace(
                        descriptor.Canvas.Inner,
                        modal,
                        cancelPops,
                        manageVisibility,
                        descriptor.Priority,
                        (nint)mapPtr,
                        mapBytes?.Length ?? 0,
                        (nint)namePtr,
                        nameBytes?.Length ?? 0,
                        (nint)(&screenId))
                    : NativeMethods.acacia_ui_screen_push(
                        descriptor.Canvas.Inner,
                        modal,
                        cancelPops,
                        manageVisibility,
                        descriptor.Priority,
                        (nint)mapPtr,
                        mapBytes?.Length ?? 0,
                        (nint)namePtr,
                        nameBytes?.Length ?? 0,
                        (nint)(&screenId));
                ThrowIfFailed(status, replace ? "Failed to replace UI screen" : "Failed to push UI screen");
            }
        }
        return screenId;
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
