#nullable enable
using System.Numerics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Window;

/// <summary>
/// Sets the cursor's look over the main window. The cursor shows in it while <see cref="Window.CursorVisible"/> asks
/// for a cursor, and is held as <see cref="Window.CursorLockMode"/> says.
/// </summary>
public static class Cursor
{
    /// <summary>
    /// Set a custom cursor image from a texture asset or runtime texture. Pass <see cref="TextureRef.Empty"/> to
    /// restore the OS default cursor at once.
    /// </summary>
    /// <remarks>
    /// The host reads a runtime texture's pixels when the next frame starts, before window cursors are weighed. Keep
    /// a runtime texture alive until the next frame starts: disposing it before then falls back to the default cursor
    /// with a warning. Edits made to the runtime texture before the next frame starts reach the cursor; edits made
    /// after it has resolved do not.
    /// </remarks>
    /// <param name="texture">
    /// Texture reference for the cursor image (RGBA8, max 256x256; recommended 32x32 or 64x64). Render textures hold
    /// no CPU pixels and are refused.
    /// </param>
    /// <param name="hotspot">Pixel offset within the texture that represents the click point.</param>
    /// <param name="mode">
    /// Auto lets the platform draw the cursor. ForceSoftware is unsupported, because the engine draws no cursor of its
    /// own.
    /// </param>
    /// <exception cref="WindowException">
    /// <paramref name="mode"/> is <see cref="CursorMode.ForceSoftware"/>, <paramref name="hotspot"/> is not finite,
    /// <paramref name="texture"/> is a render texture, the platform's pointer does not support custom cursor images,
    /// or the game does not include the <c>acacia-rendering</c> package.
    /// </exception>
    public static unsafe void SetCursor(TextureRef texture, Vector2 hotspot, CursorMode mode = CursorMode.Auto)
    {
        EnumGuards.ThrowIfUndefined(mode, nameof(mode));
        FfiTextureRef ffi = texture.ToFfi();
        WindowException.ThrowIfFailed(
            NativeMethods.acacia_cursor_set((nint)(&ffi), hotspot.X, hotspot.Y, (byte)mode),
            "Failed to set cursor image"
        );
    }

    /// <summary>
    /// Set the cursor's shape over the main window. The shape is this game's standing request and shows within a
    /// frame: a UI element that asks for a cursor of its own outranks it while the pointer is over that element, and
    /// the shape shows again after. A shape and a picture from <see cref="SetCursor"/> replace each other.
    /// </summary>
    /// <param name="icon">
    /// The shape to show. <see cref="CursorIcon.Default"/> withdraws the request, which gives the cursor back.
    /// <see cref="CursorIcon.Hidden"/> shows no cursor, also after <see cref="Window.CursorVisible"/> is set to true:
    /// that property reads false until another shape takes the place of this one.
    /// </param>
    /// <exception cref="WindowException">
    /// The platform's pointer cannot take the shape; the request before it stands. No platform refuses
    /// <see cref="CursorIcon.Default"/>.
    /// </exception>
    public static void SetIcon(CursorIcon icon)
    {
        EnumGuards.ThrowIfUndefined(icon, nameof(icon));
        WindowException.ThrowIfFailed(NativeMethods.acacia_cursor_set_icon((byte)icon), "Failed to set cursor icon");
    }
}
