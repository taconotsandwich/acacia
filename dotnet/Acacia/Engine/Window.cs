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

/// <summary>Main runtime window. Acacia v1 exposes a single gameplay window.</summary>
public sealed class Window
{
    /// <summary>The main runtime window.</summary>
    public static Window Main { get; } = new();

    private Window()
    {
    }

    /// <summary>The window title shown by the operating system.</summary>
    public string Title
    {
        get => ReadTitle();
        set => SetTitle(value);
    }

    /// <summary>The window client-area size in physical pixels.</summary>
    public WindowSize Size
    {
        get => new(Width, Height);
        set => ThrowIfFailed(NativeMethods.acacia_window_set_size(value.Width, value.Height), "failed to set window size");
    }

    /// <summary>The window client-area width in physical pixels.</summary>
    public int Width
    {
        get => RequirePositiveNative(NativeMethods.acacia_window_get_width(), "window width");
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
        get => RequirePositiveNative(NativeMethods.acacia_window_get_height(), "window height");
        set
        {
            if (value <= 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "Height must be greater than zero.");
            Size = new WindowSize(Width, value);
        }
    }

    /// <summary>The current width divided by height.</summary>
    public float AspectRatio => (float)Width / Height;

    /// <summary>The platform scale factor for the window.</summary>
    public double ScaleFactor => RequirePositiveNative(NativeMethods.acacia_window_get_scale_factor(), "window scale factor");

    /// <summary>Whether the window currently has input focus.</summary>
    public bool Focused => ReadBoolByte(NativeMethods.acacia_window_is_focused(), nameof(Focused));

    /// <summary>Whether the window is minimized.</summary>
    public bool Minimized => ReadBoolByte(NativeMethods.acacia_window_is_minimized(), nameof(Minimized));

    /// <summary>Whether a close request has been received or issued.</summary>
    public bool CloseRequested => ReadBoolByte(NativeMethods.acacia_window_is_close_requested(), nameof(CloseRequested));

    /// <summary>Whether the window size changed during the current frame.</summary>
    public bool ResizedThisFrame => ReadBoolByte(NativeMethods.acacia_window_is_resized_this_frame(), nameof(ResizedThisFrame));

    /// <summary>The runtime display mode for the window.</summary>
    public WindowMode Mode
    {
        get
        {
            var mode = (WindowMode)NativeMethods.acacia_window_get_mode();
            EnumGuards.ThrowIfUndefined(mode, nameof(Mode));
            return mode;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_window_set_mode((byte)value), "failed to set window mode");
        }
    }

    /// <summary>Whether the user can resize the window.</summary>
    public bool Resizable
    {
        get => ReadBoolByte(NativeMethods.acacia_window_is_resizable(), nameof(Resizable));
        set => ThrowIfFailed(NativeMethods.acacia_window_set_resizable(value ? (byte)1 : (byte)0), "failed to set window resizable state");
    }

    /// <summary>Whether presentation is synchronized to the display refresh.</summary>
    public bool VSync
    {
        get => ReadBoolByte(NativeMethods.acacia_window_is_vsync_enabled(), nameof(VSync));
        set => ThrowIfFailed(NativeMethods.acacia_window_set_vsync(value ? (byte)1 : (byte)0), "failed to set window vsync");
    }

    /// <summary>Whether the operating-system cursor is visible over the window.</summary>
    public bool CursorVisible
    {
        get => ReadBoolByte(NativeMethods.acacia_window_is_cursor_visible(), nameof(CursorVisible));
        set => ThrowIfFailed(NativeMethods.acacia_window_set_cursor_visible(value ? (byte)1 : (byte)0), "failed to set cursor visibility");
    }

    /// <summary>How the cursor is constrained relative to the window.</summary>
    public CursorLockMode CursorLockMode
    {
        get
        {
            var mode = (CursorLockMode)NativeMethods.acacia_window_get_cursor_lock_mode();
            EnumGuards.ThrowIfUndefined(mode, nameof(CursorLockMode));
            return mode;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_window_set_cursor_lock_mode((byte)value), "failed to set cursor lock mode");
        }
    }

    /// <summary>Requests that the backend closes the window.</summary>
    public void RequestClose()
    {
        ThrowIfFailed(NativeMethods.acacia_window_request_close(), "failed to request window close");
    }

    private static unsafe string ReadTitle()
    {
        int required = NativeMethods.acacia_window_get_title(IntPtr.Zero, 0);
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
            int written = NativeMethods.acacia_window_get_title((IntPtr)ptr, bytes.Length);
            if (written == int.MinValue)
                throw new InvalidOperationException(NativeErrors.Describe("Failed to read window title", StatusCode.InternalError));
            if (written < 0 || written > bytes.Length)
                throw new InvalidOperationException("Native window title buffer contract was violated.");
            return RuntimeReferenceGuards.GetUtf8String(bytes.AsSpan(0, written));
        }
    }

    private static unsafe void SetTitle(string value)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(value, nameof(value));
        fixed (byte* ptr = bytes)
        {
            ThrowIfFailed(NativeMethods.acacia_window_set_title((IntPtr)ptr, bytes.Length), "failed to set window title");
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
