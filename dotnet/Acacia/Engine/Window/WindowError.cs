namespace Acacia.Engine.Window;

/// <summary>Why a window or the cursor refused a call.</summary>
public enum WindowError : byte
{
    /// <summary>No window has the id, or the window has closed.</summary>
    UnknownWindow = 0,

    /// <summary>
    /// The game runs without what the call needs: its windows, or the input package for a cursor picture.
    /// </summary>
    MissingResource = 1,

    /// <summary>The title is empty or only whitespace.</summary>
    EmptyTitle = 2,

    /// <summary>A width or height is zero.</summary>
    EmptySize = 3,

    /// <summary>The platform's pointer cannot do what was asked.</summary>
    UnsupportedPointer = 4,

    /// <summary>The platform refused a clipboard exchange, or has no clipboard for the window.</summary>
    ClipboardUnavailable = 5,

    /// <summary>The window lost focus before the platform answered a clipboard exchange.</summary>
    ClipboardFocusLost = 6,

    /// <summary>A cursor hotspot is not a finite number of pixels.</summary>
    NonFiniteHotspot = 7,

    /// <summary>The engine draws no cursor of its own.</summary>
    UnsupportedSoftwareCursor = 8,

    /// <summary>A render texture cannot be a cursor picture: it holds no CPU pixels.</summary>
    NoCpuPixels = 9,

    /// <summary>No monitor the platform reports has the name.</summary>
    UnknownMonitor = 10,

    /// <summary>
    /// The platform does not say where the named monitor is, so only a fullscreen window can move to it.
    /// </summary>
    UnknownMonitorPosition = 11,

    /// <summary>The window's monitor does not list the video mode.</summary>
    UnsupportedVideoMode = 12,

    /// <summary>The window's monitor lists no video modes, so it has no exclusive fullscreen.</summary>
    UnsupportedExclusiveFullscreen = 13,

    /// <summary>Native file dialogs are unavailable on this platform or host.</summary>
    FileDialogUnavailable = 14,

    /// <summary>Another file dialog is already open for the window.</summary>
    FileDialogBusy = 15,

    /// <summary>A file dialog filter has no name, no extensions or a malformed extension.</summary>
    InvalidFileDialogFilter = 16,

    /// <summary>A path the platform file dialog returned is not valid Unicode.</summary>
    InvalidFileDialogPath = 17,

    /// <summary>A cursor picture or a window icon from a texture needs the <c>acacia-rendering</c> package.</summary>
    RenderingUnavailable = 18,

    /// <summary>The texture cannot be made into a window icon.</summary>
    UnsupportedWindowIcon = 19,

    /// <summary>The set of allowed orientations holds none.</summary>
    EmptyOrientations = 20,
}
