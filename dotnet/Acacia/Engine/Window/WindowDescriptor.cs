namespace Acacia.Engine.Window;

/// <summary>Settings used when creating a runtime window.</summary>
public sealed class WindowDescriptor
{
    private string _title = "Acacia";
    private WindowSize _size = new(1920, 1080);
    private WindowMode _mode = WindowMode.Windowed;
    private PresentMode _presentMode = PresentMode.On;
    private CursorLockMode _cursorLockMode = CursorLockMode.None;
    private WindowTheme _theme = WindowTheme.System;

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

    /// <summary>
    /// How the window's frames reach the display. A surface that lacks the mode presents in the next one the mode's
    /// fallback list names.
    /// </summary>
    public PresentMode PresentMode
    {
        get => _presentMode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _presentMode = value;
        }
    }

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

    /// <summary>The look of the window's frame and system controls.</summary>
    public WindowTheme Theme
    {
        get => _theme;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _theme = value;
        }
    }
}
