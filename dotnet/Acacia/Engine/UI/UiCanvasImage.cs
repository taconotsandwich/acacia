using Acacia.Engine.Rendering;

namespace Acacia.Engine.UI;

public sealed partial class UiCanvas
{
    /// <summary>
    /// Show <paramref name="texture"/> in <paramref name="element"/> of this
    /// canvas, where the element's image goes, in place of what its document
    /// says it draws.
    /// </summary>
    /// <remarks>
    /// The element is scaled into its box the way any image is and draws what
    /// the texture held at the end of the frame before, so a camera can draw
    /// into a texture this canvas shows. Showing another texture replaces the
    /// one shown. The element keeps showing it until <see cref="ClearImage"/>,
    /// until the texture is disposed, or until the canvas loads its document
    /// again.
    /// </remarks>
    /// <exception cref="ArgumentException">
    /// The element is not a live element of this canvas, the texture is not
    /// one of the default format, or something else already shows an image in
    /// the element. The element keeps what it showed.
    /// </exception>
    public void ShowImage(UiElementId element, RenderTexture texture)
    {
        ArgumentNullException.ThrowIfNull(texture);
        ulong handle = texture.Handle;
        EnsureImageElement(element);
        ThrowIfRefused(
            NativeMethods.acacia_ui_element_render_texture_set(
                Entity.Inner, element.Slot, element.Generation, handle),
            nameof(texture));
    }

    /// <summary>
    /// Show the runtime <paramref name="texture"/> in
    /// <paramref name="element"/> of this canvas, where the element's image
    /// goes, in place of what its document says it draws.
    /// </summary>
    /// <remarks>
    /// The texture must be <see cref="RuntimeTexture.TextureFormat.RGBA8Srgb"/>, as
    /// <see cref="RuntimeTexture.FromImage"/> makes it by default, and applied while
    /// a GPU is present, so it has a GPU texture. The element is scaled into
    /// its box the way any image is and draws what the texture held at the end
    /// of the frame before, so new pixels applied to it show up. Showing
    /// another texture replaces the one shown. The element keeps showing it
    /// until <see cref="ClearImage"/>, until the texture is disposed, or until
    /// the canvas loads its document again.
    /// </remarks>
    /// <exception cref="ArgumentException">
    /// The element is not a live element of this canvas, the texture is not
    /// an applied RGBA8Srgb texture, or something else already shows an image
    /// in the element. The element keeps what it showed.
    /// </exception>
    public void ShowImage(UiElementId element, RuntimeTexture texture)
    {
        ArgumentNullException.ThrowIfNull(texture);
        ulong handle = texture.Handle;
        EnsureImageElement(element);
        ThrowIfRefused(
            NativeMethods.acacia_ui_element_texture_set(
                Entity.Inner, element.Slot, element.Generation, handle),
            nameof(texture));
    }

    /// <summary>
    /// Stop showing the image <paramref name="element"/> was handed, so it
    /// draws what its document says again. An element that was handed none is
    /// left as it is.
    /// </summary>
    /// <exception cref="ArgumentException">
    /// The element is not a live element of this canvas.
    /// </exception>
    public void ClearImage(UiElementId element)
    {
        EnsureImageElement(element);
        ThrowIfRefused(
            NativeMethods.acacia_ui_element_render_texture_set(
                Entity.Inner, element.Slot, element.Generation, 0),
            nameof(element));
    }

    private void EnsureImageElement(UiElementId element)
    {
        if (element.IsNone)
            throw new ArgumentException("An image must be shown in an element.", nameof(element));
        EntityGuards.EnsureAlive(Entity.Inner);
    }

    private static void ThrowIfRefused(StatusCode status, string parameter)
    {
        if (status == StatusCode.InvalidArgument)
            throw new ArgumentException(
                NativeErrors.Describe("The element cannot show this image", status), parameter);
        ThrowIfFailed(status, "Failed to set a UiCanvas element image");
    }
}
