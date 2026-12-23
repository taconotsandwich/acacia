#nullable enable
using System.Numerics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Window;

/// <summary>
/// Sets the cursor's look over the main window. Whether the cursor shows, and how it is held, belong to
/// <see cref="Window.CursorVisible"/> and <see cref="Window.CursorLockMode"/>.
/// </summary>
public static class Cursor
{
    /// <summary>
    /// Set a custom cursor image. Pass null texture to restore the OS default cursor.
    /// </summary>
    /// <param name="texture">Texture for the cursor image (max 256x256; recommended 32x32 or 64x64).</param>
    /// <param name="hotspot">Pixel offset within the texture that represents the click point.</param>
    /// <param name="mode">
    /// Auto lets the platform draw the cursor. ForceSoftware is unsupported, because the engine draws no cursor of its
    /// own.
    /// </param>
    public static void SetCursor(RuntimeTexture? texture, Vector2 hotspot, CursorMode mode = CursorMode.Auto)
    {
        EnumGuards.ThrowIfUndefined(mode, nameof(mode));
        NativeErrors.ThrowIfFailed(
            NativeMethods.acacia_cursor_set_custom(texture?.Handle ?? 0, hotspot.X, hotspot.Y, (byte)mode),
            "Failed to set cursor image"
        );
    }
}
