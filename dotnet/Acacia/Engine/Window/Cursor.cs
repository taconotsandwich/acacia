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
    /// Set a custom cursor image. Pass null texture to restore the OS default cursor.
    /// </summary>
    /// <param name="texture">Texture for the cursor image (max 256x256; recommended 32x32 or 64x64).</param>
    /// <param name="hotspot">Pixel offset within the texture that represents the click point.</param>
    /// <param name="mode">
    /// Auto lets the platform draw the cursor. ForceSoftware is unsupported, because the engine draws no cursor of its
    /// own.
    /// </param>
    [NoRustTwin("A cursor picture is a runtime texture, which a Rust script can neither create nor hold.")]
    public static void SetCursor(RuntimeTexture? texture, Vector2 hotspot, CursorMode mode = CursorMode.Auto)
    {
        EnumGuards.ThrowIfUndefined(mode, nameof(mode));
        NativeErrors.ThrowIfFailed(
            NativeMethods.acacia_cursor_set_custom(texture?.Handle ?? 0, hotspot.X, hotspot.Y, (byte)mode),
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
    /// <exception cref="PlatformNotSupportedException">
    /// The platform's pointer cannot take the shape; the request before it stands. No platform refuses
    /// <see cref="CursorIcon.Default"/>.
    /// </exception>
    public static void SetIcon(CursorIcon icon)
    {
        EnumGuards.ThrowIfUndefined(icon, nameof(icon));
        NativeErrors.ThrowIfFailed(NativeMethods.acacia_cursor_set_icon((byte)icon), "Failed to set cursor icon");
    }
}
