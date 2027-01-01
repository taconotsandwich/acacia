using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using static Acacia.Engine.Window.WindowException;

namespace Acacia.Engine.Window;

/// <summary>
/// One of the game's windows. Two <see cref="Window"/> objects are equal when they stand for the same window.
/// </summary>
public sealed partial class Window : IEquatable<Window>
{
    /// <summary>The main runtime window.</summary>
    public static Window Main { get; } = new(WindowId.Primary);

    private Window(WindowId id)
    {
        Id = id;
    }

    /// <summary>Create a runtime window.</summary>
    public static unsafe Window Create(WindowDescriptor descriptor)
    {
        if (descriptor is null)
            throw new ArgumentNullException(nameof(descriptor));

        byte[] titleBytes = RuntimeReferenceGuards.GetUtf8Bytes(descriptor.Title, nameof(descriptor.Title));
        fixed (byte* titlePtr = titleBytes)
        {
            var ffi = new FfiWindowDescriptor
            {
                Width = descriptor.Size.Width,
                Height = descriptor.Size.Height,
                Resizable = descriptor.Resizable ? (byte)1 : (byte)0,
                Transparent = descriptor.Transparent ? (byte)1 : (byte)0,
                Decorations = descriptor.Decorations ? (byte)1 : (byte)0,
                ClickThrough = descriptor.ClickThrough ? (byte)1 : (byte)0,
                FitPrimaryMonitor = descriptor.FitPrimaryMonitor ? (byte)1 : (byte)0,
                AlwaysOnTop = descriptor.AlwaysOnTop ? (byte)1 : (byte)0,
                Mode = (byte)descriptor.Mode,
                PresentMode = (byte)descriptor.PresentMode,
                CursorVisible = descriptor.CursorVisible ? (byte)1 : (byte)0,
                CursorLockMode = (byte)descriptor.CursorLockMode,
                Theme = (byte)descriptor.Theme,
            };
            ulong id = 0;
            ThrowIfFailed(
                NativeMethods.acacia_window_create((IntPtr)titlePtr, titleBytes.Length, (IntPtr)(&ffi), (IntPtr)(&id)),
                "failed to create window"
            );
            return new Window(new WindowId(id));
        }
    }

    /// <summary>Return a runtime window wrapper when the id is known.</summary>
    public static Window? TryGet(WindowId id)
    {
        byte exists = NativeMethods.acacia_window_exists(id.Value);
        if (exists == 0)
            return null;
        if (exists == 1)
            return id == WindowId.Primary ? Main : new Window(id);
        throw new InvalidOperationException($"Window existence check returned invalid native boolean value {exists}.");
    }

    /// <summary>Known runtime windows.</summary>
    public static IReadOnlyList<Window> All => ReadAll();

    /// <summary>The stable runtime id for this window.</summary>
    public WindowId Id { get; }

    /// <summary>Whether this is the primary runtime window.</summary>
    public bool IsPrimary => Id == WindowId.Primary;

    /// <summary>Whether <paramref name="other"/> stands for the same window.</summary>
    public bool Equals(Window? other) => other is not null && Id == other.Id;

    /// <inheritdoc/>
    public override bool Equals(object? obj) => Equals(obj as Window);

    /// <inheritdoc/>
    public override int GetHashCode() => Id.GetHashCode();

    /// <summary>Whether both stand for the same window, or both are null.</summary>
    public static bool operator ==(Window? left, Window? right) => left is null ? right is null : left.Equals(right);

    /// <summary>Whether the two stand for different windows, or only one is null.</summary>
    public static bool operator !=(Window? left, Window? right) => !(left == right);

    /// <summary>The window title shown by the operating system.</summary>
    public string Title
    {
        get => ReadTitle(Id);
        set => SetTitle(Id, value);
    }

    /// <summary>The window client-area size in physical pixels.</summary>
    public WindowSize Size
    {
        get => new(Width, Height);
        set =>
            ThrowIfFailed(
                NativeMethods.acacia_window_set_size_by_id(Id.Value, value.Width, value.Height),
                "failed to set window size"
            );
    }

    /// <summary>The window client-area width in physical pixels.</summary>
    public int Width
    {
        get => RequirePositiveNative(NativeMethods.acacia_window_get_width_by_id(Id.Value), "window width");
        set
        {
            if (value <= 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "Width must be greater than zero.");
            Size = new WindowSize(value, Height);
        }
    }

    /// <summary>The window client-area height in physical pixels.</summary>
    public int Height
    {
        get => RequirePositiveNative(NativeMethods.acacia_window_get_height_by_id(Id.Value), "window height");
        set
        {
            if (value <= 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "Height must be greater than zero.");
            Size = new WindowSize(Width, value);
        }
    }

    /// <summary>The client-area size in logical points, preserving fractional DPI scaling.</summary>
    public System.Numerics.Vector2 LogicalSize => ToLogicalSize(Size, ScaleFactor);

    internal static System.Numerics.Vector2 ToLogicalSize(WindowSize physicalSize, double scaleFactor)
    {
        if (physicalSize.Width <= 0 || physicalSize.Height <= 0)
            throw new ArgumentOutOfRangeException(nameof(physicalSize), "Physical size must be greater than zero.");
        if (!double.IsFinite(scaleFactor) || scaleFactor <= 0d)
            throw new ArgumentOutOfRangeException(
                nameof(scaleFactor),
                "Scale factor must be finite and greater than zero."
            );
        var logical = new System.Numerics.Vector2(
            (float)(physicalSize.Width / scaleFactor),
            (float)(physicalSize.Height / scaleFactor)
        );
        if (!float.IsFinite(logical.X) || !float.IsFinite(logical.Y) || logical.X <= 0f || logical.Y <= 0f)
            throw new ArgumentOutOfRangeException(
                nameof(scaleFactor),
                "Scale factor produces an invalid logical size."
            );
        return logical;
    }

    /// <summary>The current width divided by height.</summary>
    public float AspectRatio => (float)Width / Height;

    /// <summary>The platform scale factor for the window.</summary>
    public double ScaleFactor =>
        RequirePositiveNative(NativeMethods.acacia_window_get_scale_factor_by_id(Id.Value), "window scale factor");

    /// <summary>Whether the window currently has input focus.</summary>
    public bool Focused => ReadBoolByte(NativeMethods.acacia_window_is_focused_by_id(Id.Value), nameof(Focused));

    /// <summary>Whether the window is minimized.</summary>
    public bool Minimized => ReadBoolByte(NativeMethods.acacia_window_is_minimized_by_id(Id.Value), nameof(Minimized));

    /// <summary>
    /// The paths of the files and folders dropped on the window this frame, in the order the platform reported them.
    /// </summary>
    public unsafe IReadOnlyList<string> DroppedFiles
    {
        get
        {
            int count = NativeMethods.acacia_window_get_dropped_file_count_by_id(Id.Value);
            if (count < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Failed to read window dropped files"));
            var paths = new string[count];
            for (int index = 0; index < count; index++)
                paths[index] = ReadDroppedFile(index);
            return paths;
        }
    }

    private unsafe string ReadDroppedFile(int index)
    {
        int required = NativeMethods.acacia_window_get_dropped_file_by_id(Id.Value, index, IntPtr.Zero, 0);
        if (required == int.MinValue)
            throw new InvalidOperationException(NativeErrors.Describe("Failed to read window dropped file"));
        if (required == 0)
            return string.Empty;
        byte[] bytes = new byte[required < 0 ? -required : required];
        fixed (byte* ptr = bytes)
        {
            int written = NativeMethods.acacia_window_get_dropped_file_by_id(
                Id.Value,
                index,
                (IntPtr)ptr,
                bytes.Length
            );
            if (written == int.MinValue)
                throw new InvalidOperationException(NativeErrors.Describe("Failed to read window dropped file"));
            if (written < 0 || written > bytes.Length)
                throw new InvalidOperationException("Native dropped file buffer contract was violated.");
            return RuntimeReferenceGuards.GetUtf8String(bytes.AsSpan(0, written));
        }
    }

    /// <summary>
    /// Whether the window is maximized, as the platform last reported it. Setting it maximizes or restores the
    /// window; the platform says after the frame whether it did.
    /// </summary>
    public bool Maximized
    {
        get => ReadBoolByte(NativeMethods.acacia_window_is_maximized_by_id(Id.Value), nameof(Maximized));
        set =>
            ThrowIfFailed(
                NativeMethods.acacia_window_set_maximized_by_id(Id.Value, value ? (byte)1 : (byte)0),
                "failed to maximize or restore the window"
            );
    }

    /// <summary>
    /// The smallest client area the user can resize the window to, in physical pixels, or null when it has no
    /// minimum.
    /// </summary>
    public unsafe WindowSize? MinSize
    {
        get
        {
            int width = 0;
            int height = 0;
            byte found = NativeMethods.acacia_window_get_min_size_by_id(Id.Value, (IntPtr)(&width), (IntPtr)(&height));
            return ReadFound(found, nameof(MinSize)) ? new WindowSize(width, height) : null;
        }
        set =>
            ThrowIfFailed(
                NativeMethods.acacia_window_set_min_size_by_id(
                    Id.Value,
                    value is null ? (byte)0 : (byte)1,
                    value?.Width ?? 0,
                    value?.Height ?? 0
                ),
                "failed to set window minimum size"
            );
    }

    /// <summary>
    /// Where the window's client area sits on the desktop, its top-left corner in physical pixels, or null where
    /// the platform does not say, as on Wayland, the web and mobile.
    /// </summary>
    public unsafe Vector2Int? Position
    {
        get
        {
            int x = 0;
            int y = 0;
            byte found = NativeMethods.acacia_window_get_position_by_id(Id.Value, (IntPtr)(&x), (IntPtr)(&y));
            return ReadFound(found, nameof(Position)) ? new Vector2Int(x, y) : null;
        }
    }

    /// <summary>
    /// Moves the window so its client area's top-left corner sits at <paramref name="position"/> on the desktop, in
    /// physical pixels. A platform that keeps windows from placing themselves leaves it where it is.
    /// </summary>
    public void SetPosition(Vector2Int position)
    {
        ThrowIfFailed(
            NativeMethods.acacia_window_set_position_by_id(Id.Value, position.X, position.Y),
            "failed to move window"
        );
    }

    /// <summary>Seconds an outstanding frame request has waited for presentation submission.
    /// Zero when idle. This is not a display scan-out timestamp.</summary>
    public double PresentationWaitSeconds
    {
        get
        {
            double seconds = NativeMethods.acacia_window_get_presentation_wait_seconds_by_id(Id.Value);
            if (!double.IsFinite(seconds) || seconds < 0)
                throw new InvalidOperationException("Window presentation timing is unavailable.");
            return seconds;
        }
    }

    /// <summary>Whether a close request has been received or issued.</summary>
    public bool CloseRequested =>
        ReadBoolByte(NativeMethods.acacia_window_is_close_requested_by_id(Id.Value), nameof(CloseRequested));

    /// <summary>Whether the window size changed during the current frame.</summary>
    public bool ResizedThisFrame =>
        ReadBoolByte(NativeMethods.acacia_window_is_resized_this_frame_by_id(Id.Value), nameof(ResizedThisFrame));

    /// <summary>The runtime display mode for the window.</summary>
    public WindowMode Mode
    {
        get
        {
            var mode = (WindowMode)NativeMethods.acacia_window_get_mode_by_id(Id.Value);
            EnumGuards.ThrowIfUndefined(mode, nameof(Mode));
            return mode;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_window_set_mode_by_id(Id.Value, (byte)value),
                "failed to set window mode"
            );
        }
    }

    /// <summary>Whether the user can resize the window.</summary>
    public bool Resizable
    {
        get => ReadBoolByte(NativeMethods.acacia_window_is_resizable_by_id(Id.Value), nameof(Resizable));
        set =>
            ThrowIfFailed(
                NativeMethods.acacia_window_set_resizable_by_id(Id.Value, value ? (byte)1 : (byte)0),
                "failed to set window resizable state"
            );
    }

    /// <summary>
    /// How the window's frames reach the display. A surface that lacks the mode presents in the next one the mode's
    /// fallback list names, and this keeps reporting the mode asked for.
    /// </summary>
    public PresentMode PresentMode
    {
        get
        {
            var mode = (PresentMode)NativeMethods.acacia_window_get_present_mode_by_id(Id.Value);
            EnumGuards.ThrowIfUndefined(mode, nameof(PresentMode));
            return mode;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_window_set_present_mode_by_id(Id.Value, (byte)value),
                "failed to set window present mode"
            );
        }
    }

    /// <summary>
    /// The look of the window's frame and system controls: the theme it was given, or under
    /// <see cref="WindowTheme.System"/> the one the platform shows, once the platform says.
    /// </summary>
    public WindowTheme Theme
    {
        get
        {
            var theme = (WindowTheme)NativeMethods.acacia_window_get_theme_by_id(Id.Value);
            EnumGuards.ThrowIfUndefined(theme, nameof(Theme));
            return theme;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_window_set_theme_by_id(Id.Value, (byte)value),
                "failed to set window theme"
            );
        }
    }

    /// <summary>
    /// Whether the operating-system cursor is visible over the window. Setting it to false hides the cursor in every
    /// shape. Setting it to true shows the cursor in its shape: one whose shape is <see cref="CursorIcon.Hidden"/>
    /// stays hidden, and this reads false, until another shape takes its place.
    /// </summary>
    public bool CursorVisible
    {
        get => ReadBoolByte(NativeMethods.acacia_window_is_cursor_visible_by_id(Id.Value), nameof(CursorVisible));
        set =>
            ThrowIfFailed(
                NativeMethods.acacia_window_set_cursor_visible_by_id(Id.Value, value ? (byte)1 : (byte)0),
                "failed to set cursor visibility"
            );
    }

    /// <summary>How the cursor is constrained relative to the window.</summary>
    public CursorLockMode CursorLockMode
    {
        get
        {
            var mode = (CursorLockMode)NativeMethods.acacia_window_get_cursor_lock_mode_by_id(Id.Value);
            EnumGuards.ThrowIfUndefined(mode, nameof(CursorLockMode));
            return mode;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_window_set_cursor_lock_mode_by_id(Id.Value, (byte)value),
                "failed to set cursor lock mode"
            );
        }
    }

    /// <summary>Requests that the backend closes the window.</summary>
    public void RequestClose()
    {
        ThrowIfFailed(NativeMethods.acacia_window_request_close_by_id(Id.Value), "failed to request window close");
    }

    /// <summary>
    /// Draws the user's eye to the window, as a flashing taskbar entry or a bouncing dock icon does, until it gains
    /// focus. A platform without such a signal ignores it.
    /// </summary>
    public void RequestAttention()
    {
        ThrowIfFailed(
            NativeMethods.acacia_window_request_attention_by_id(Id.Value),
            "failed to request attention for the window"
        );
    }

    /// <summary>
    /// Whether this window is currently holding a platform keep-screen-awake request, as actually applied by the
    /// operating system. Setting this property to <see langword="true"/> requests keeping the display awake while
    /// this window is open; platforms without support leave it <see langword="false"/> without throwing. The request
    /// is released automatically when the window closes or the game exits.
    /// </summary>
    public bool KeepScreenAwake
    {
        get => ReadBoolByte(NativeMethods.acacia_window_get_keep_screen_awake_by_id(Id.Value), nameof(KeepScreenAwake));
        set =>
            ThrowIfFailed(
                NativeMethods.acacia_window_set_keep_screen_awake_by_id(Id.Value, value ? (byte)1 : (byte)0),
                "failed to set keep screen awake"
            );
    }

    /// <summary>
    /// Sets the window's icon from a texture asset or runtime texture. Pass <see cref="TextureRef.Empty"/> to
    /// restore the platform default icon.
    /// </summary>
    /// <remarks>
    /// The host resolves a runtime texture's pixels when the next frame starts. Keep a runtime texture alive until
    /// the next frame starts. Render textures hold no CPU pixels and are refused. Runtime window icons apply on
    /// Windows and Linux X11; macOS, Wayland, web, and mobile platforms ignore the request and log a warning once.
    /// </remarks>
    /// <exception cref="WindowException">
    /// The game does not include the <c>acacia-rendering</c> package.
    /// </exception>
    public unsafe void SetIcon(TextureRef icon)
    {
        FfiTextureRef ffi = icon.ToFfi();
        ThrowIfFailed(NativeMethods.acacia_window_set_icon_by_id(Id.Value, (nint)(&ffi)), "failed to set window icon");
    }

    private static unsafe IReadOnlyList<Window> ReadAll()
    {
        int required = NativeMethods.acacia_window_get_ids(IntPtr.Zero, 0);
        if (required == int.MinValue)
            throw new InvalidOperationException(
                NativeErrors.Describe("Failed to read windows", StatusCode.InternalError)
            );

        int count = required < 0 ? -required : required;
        ulong[] ids = new ulong[count];
        fixed (ulong* idsPtr = ids)
        {
            int written = NativeMethods.acacia_window_get_ids((IntPtr)idsPtr, ids.Length);
            if (written == int.MinValue)
                throw new InvalidOperationException(
                    NativeErrors.Describe("Failed to read windows", StatusCode.InternalError)
                );
            if (written < 0 || written > ids.Length)
                throw new InvalidOperationException("Native window id buffer contract was violated.");

            var windows = new List<Window>(written);
            for (int i = 0; i < written; i++)
            {
                var id = new WindowId(ids[i]);
                windows.Add(id == WindowId.Primary ? Main : new Window(id));
            }
            return windows;
        }
    }

    private static unsafe string ReadTitle(WindowId id)
    {
        int required = NativeMethods.acacia_window_get_title_by_id(id.Value, IntPtr.Zero, 0);
        if (required == int.MinValue)
            throw new InvalidOperationException(
                NativeErrors.Describe("Failed to read window title", StatusCode.InternalError)
            );
        if (required == 0)
        {
            return string.Empty;
        }

        int length = required < 0 ? -required : required;
        byte[] bytes = new byte[length];
        fixed (byte* ptr = bytes)
        {
            int written = NativeMethods.acacia_window_get_title_by_id(id.Value, (IntPtr)ptr, bytes.Length);
            if (written == int.MinValue)
                throw new InvalidOperationException(
                    NativeErrors.Describe("Failed to read window title", StatusCode.InternalError)
                );
            if (written < 0 || written > bytes.Length)
                throw new InvalidOperationException("Native window title buffer contract was violated.");
            return RuntimeReferenceGuards.GetUtf8String(bytes.AsSpan(0, written));
        }
    }

    private static unsafe void SetTitle(WindowId id, string value)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(value, nameof(value));
        fixed (byte* ptr = bytes)
        {
            ThrowIfFailed(
                NativeMethods.acacia_window_set_title_by_id(id.Value, (IntPtr)ptr, bytes.Length),
                "failed to set window title"
            );
        }
    }

    private static int RequirePositiveNative(int value, string name)
    {
        if (value <= 0)
            throw new InvalidOperationException($"Native {name} must be greater than zero.");
        return value;
    }

    private static double RequirePositiveNative(double value, string name)
    {
        if (!double.IsFinite(value) || value <= 0d)
            throw new InvalidOperationException($"Native {name} must be finite and greater than zero.");
        return value;
    }

    /// <summary>Whether a native read that answers 1 for a value, 0 for none and 255 on error found one.</summary>
    private static bool ReadFound(byte value, string name)
    {
        if (value is 0)
            return false;
        if (value is 1)
            return true;
        throw new InvalidOperationException(NativeErrors.Describe($"Failed to read window {name}"));
    }

    private static bool ReadBoolByte(byte value, string name)
    {
        if (value is 0)
            return false;
        if (value is 1)
            return true;
        throw new InvalidOperationException($"{name} returned invalid native boolean value {value}.");
    }
}
