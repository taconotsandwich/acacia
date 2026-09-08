namespace Acacia.Engine;

/// <summary>Runtime display mode for the main application window.</summary>
public enum WindowMode : byte
{
    /// <summary>A decorated desktop window.</summary>
    Windowed = 0,
    /// <summary>A borderless fullscreen window on the current monitor.</summary>
    Borderless = 1,
    /// <summary>Exclusive fullscreen when supported by the backend.</summary>
    Exclusive = 2,
}

/// <summary>Stable runtime id for a native window.</summary>
public readonly struct WindowId : IEquatable<WindowId>
{
    /// <summary>The primary runtime window id.</summary>
    public static WindowId Primary { get; } = new(0);

    /// <summary>Raw native window id value.</summary>
    public ulong Value { get; }

    public WindowId(ulong value)
    {
        Value = value;
    }

    public bool Equals(WindowId other) => Value == other.Value;
    public override bool Equals(object? obj) => obj is WindowId other && Equals(other);
    public override int GetHashCode() => Value.GetHashCode();
    public static bool operator ==(WindowId left, WindowId right) => left.Equals(right);
    public static bool operator !=(WindowId left, WindowId right) => !left.Equals(right);
    public override string ToString() => Value.ToString();
}

/// <summary>Physical pixel size for a window client area.</summary>
public readonly struct WindowSize : IEquatable<WindowSize>
{
    /// <summary>Width in physical pixels.</summary>
    public int Width { get; }

    /// <summary>Height in physical pixels.</summary>
    public int Height { get; }

    /// <summary>Creates a physical window size.</summary>
    public WindowSize(int width, int height)
    {
        if (width <= 0) throw new ArgumentOutOfRangeException(nameof(width), "Width must be greater than zero.");
        if (height <= 0) throw new ArgumentOutOfRangeException(nameof(height), "Height must be greater than zero.");

        Width = width;
        Height = height;
    }

    public bool Equals(WindowSize other) => Width == other.Width && Height == other.Height;
    public override bool Equals(object? obj) => obj is WindowSize other && Equals(other);
    public override int GetHashCode() => HashCode.Combine(Width, Height);
    public static bool operator ==(WindowSize left, WindowSize right) => left.Equals(right);
    public static bool operator !=(WindowSize left, WindowSize right) => !left.Equals(right);
    public override string ToString() => $"{Width}x{Height}";
}

/// <summary>Settings used when creating a runtime window.</summary>
public sealed class WindowDescriptor
{
    private string _title = "Acacia";
    private WindowSize _size = new(1920, 1080);
    private WindowMode _mode = WindowMode.Windowed;
    private CursorLockMode _cursorLockMode = CursorLockMode.None;

    /// <summary>The window title shown by the operating system.</summary>
    public string Title
    {
        get => _title;
        set
        {
            RuntimeReferenceGuards.RequireName(value, nameof(value));
            _title = value;
        }
    }

    /// <summary>The requested window client-area size in physical pixels.</summary>
    public WindowSize Size
    {
        get => _size;
        set => _size = value;
    }

    /// <summary>Whether the user can resize the window.</summary>
    public bool Resizable { get; set; } = true;

    /// <summary>Whether the window composites its alpha channel over the desktop.</summary>
    public bool Transparent { get; set; }

    /// <summary>Whether the operating system draws a frame around the window.</summary>
    public bool Decorations { get; set; } = true;

    /// <summary>Whether pointer input passes through the window to applications beneath it.</summary>
    public bool ClickThrough { get; set; }

    /// <summary>Whether the window covers the primary monitor without entering fullscreen.</summary>
    public bool FitPrimaryMonitor { get; set; }

    /// <summary>Whether the window stays above normal application windows.</summary>
    public bool AlwaysOnTop { get; set; }

    /// <summary>The requested display mode.</summary>
    public WindowMode Mode
    {
        get => _mode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _mode = value;
        }
    }

    /// <summary>Whether presentation should synchronize to display refresh.</summary>
    public bool VSync { get; set; } = true;

    /// <summary>Whether the operating-system cursor starts visible over the window.</summary>
    public bool CursorVisible { get; set; } = true;

    /// <summary>How the cursor starts constrained relative to the window.</summary>
    public CursorLockMode CursorLockMode
    {
        get => _cursorLockMode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _cursorLockMode = value;
        }
    }
}

/// <summary>Runtime native window.</summary>
public sealed class Window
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
                TitlePtr = (IntPtr)titlePtr,
                TitleLen = titleBytes.Length,
                Width = descriptor.Size.Width,
                Height = descriptor.Size.Height,
                Resizable = descriptor.Resizable ? (byte)1 : (byte)0,
                Transparent = descriptor.Transparent ? (byte)1 : (byte)0,
                Decorations = descriptor.Decorations ? (byte)1 : (byte)0,
                ClickThrough = descriptor.ClickThrough ? (byte)1 : (byte)0,
                FitPrimaryMonitor = descriptor.FitPrimaryMonitor ? (byte)1 : (byte)0,
                AlwaysOnTop = descriptor.AlwaysOnTop ? (byte)1 : (byte)0,
                Mode = (byte)descriptor.Mode,
                Vsync = descriptor.VSync ? (byte)1 : (byte)0,
                CursorVisible = descriptor.CursorVisible ? (byte)1 : (byte)0,
                CursorLockMode = (byte)descriptor.CursorLockMode,
            };
            ulong id = 0;
            ThrowIfFailed(
                NativeMethods.acacia_window_create((IntPtr)(&ffi), (IntPtr)(&id)),
                "failed to create window");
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
        set => ThrowIfFailed(NativeMethods.acacia_window_set_size_by_id(Id.Value, value.Width, value.Height), "failed to set window size");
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
            throw new ArgumentOutOfRangeException(nameof(scaleFactor), "Scale factor must be finite and greater than zero.");
        var logical = new System.Numerics.Vector2(
            (float)(physicalSize.Width / scaleFactor), (float)(physicalSize.Height / scaleFactor));
        if (!float.IsFinite(logical.X) || !float.IsFinite(logical.Y) || logical.X <= 0f || logical.Y <= 0f)
            throw new ArgumentOutOfRangeException(nameof(scaleFactor), "Scale factor produces an invalid logical size.");
        return logical;
    }

    /// <summary>The current width divided by height.</summary>
    public float AspectRatio => (float)Width / Height;

    /// <summary>The platform scale factor for the window.</summary>
    public double ScaleFactor => RequirePositiveNative(NativeMethods.acacia_window_get_scale_factor_by_id(Id.Value), "window scale factor");

    /// <summary>Whether the window currently has input focus.</summary>
    public bool Focused => ReadBoolByte(NativeMethods.acacia_window_is_focused_by_id(Id.Value), nameof(Focused));

    /// <summary>Whether the window is minimized.</summary>
    public bool Minimized => ReadBoolByte(NativeMethods.acacia_window_is_minimized_by_id(Id.Value), nameof(Minimized));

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
    public bool CloseRequested => ReadBoolByte(NativeMethods.acacia_window_is_close_requested_by_id(Id.Value), nameof(CloseRequested));

    /// <summary>Whether the window size changed during the current frame.</summary>
    public bool ResizedThisFrame => ReadBoolByte(NativeMethods.acacia_window_is_resized_this_frame_by_id(Id.Value), nameof(ResizedThisFrame));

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
            ThrowIfFailed(NativeMethods.acacia_window_set_mode_by_id(Id.Value, (byte)value), "failed to set window mode");
        }
    }

    /// <summary>Whether the user can resize the window.</summary>
    public bool Resizable
    {
        get => ReadBoolByte(NativeMethods.acacia_window_is_resizable_by_id(Id.Value), nameof(Resizable));
        set => ThrowIfFailed(NativeMethods.acacia_window_set_resizable_by_id(Id.Value, value ? (byte)1 : (byte)0), "failed to set window resizable state");
    }

    /// <summary>Whether presentation is synchronized to the display refresh.</summary>
    public bool VSync
    {
        get => ReadBoolByte(NativeMethods.acacia_window_is_vsync_enabled_by_id(Id.Value), nameof(VSync));
        set => ThrowIfFailed(NativeMethods.acacia_window_set_vsync_by_id(Id.Value, value ? (byte)1 : (byte)0), "failed to set window vsync");
    }

    /// <summary>Whether the operating-system cursor is visible over the window.</summary>
    public bool CursorVisible
    {
        get => ReadBoolByte(NativeMethods.acacia_window_is_cursor_visible_by_id(Id.Value), nameof(CursorVisible));
        set => ThrowIfFailed(NativeMethods.acacia_window_set_cursor_visible_by_id(Id.Value, value ? (byte)1 : (byte)0), "failed to set cursor visibility");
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
            ThrowIfFailed(NativeMethods.acacia_window_set_cursor_lock_mode_by_id(Id.Value, (byte)value), "failed to set cursor lock mode");
        }
    }

    /// <summary>Whether committed text input is enabled for this window.</summary>
    public bool TextInputEnabled
    {
        get => ReadBoolByte(NativeMethods.acacia_window_is_text_input_enabled_by_id(Id.Value), nameof(TextInputEnabled));
        set => ThrowIfFailed(NativeMethods.acacia_window_set_text_input_enabled_by_id(Id.Value, value ? (byte)1 : (byte)0), "failed to set window text input state");
    }

    /// <summary>Requests that the backend closes the window.</summary>
    public void RequestClose()
    {
        ThrowIfFailed(NativeMethods.acacia_window_request_close_by_id(Id.Value), "failed to request window close");
    }

    private static unsafe IReadOnlyList<Window> ReadAll()
    {
        int required = NativeMethods.acacia_windows_get_ids(IntPtr.Zero, 0);
        if (required == int.MinValue)
            throw new InvalidOperationException(NativeErrors.Describe("Failed to read windows", StatusCode.InternalError));

        int count = required < 0 ? -required : required;
        ulong[] ids = new ulong[count];
        fixed (ulong* idsPtr = ids)
        {
            int written = NativeMethods.acacia_windows_get_ids((IntPtr)idsPtr, ids.Length);
            if (written == int.MinValue)
                throw new InvalidOperationException(NativeErrors.Describe("Failed to read windows", StatusCode.InternalError));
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
            throw new InvalidOperationException(NativeErrors.Describe("Failed to read window title", StatusCode.InternalError));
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
                throw new InvalidOperationException(NativeErrors.Describe("Failed to read window title", StatusCode.InternalError));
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
            ThrowIfFailed(NativeMethods.acacia_window_set_title_by_id(id.Value, (IntPtr)ptr, bytes.Length), "failed to set window title");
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

    private static bool ReadBoolByte(byte value, string name)
    {
        if (value is 0)
            return false;
        if (value is 1)
            return true;
        throw new InvalidOperationException($"{name} returned invalid native boolean value {value}.");
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
        {
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
        }
    }
}
