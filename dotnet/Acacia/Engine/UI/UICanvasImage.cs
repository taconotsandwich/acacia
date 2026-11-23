using Acacia.Engine.Rendering;

namespace Acacia.Engine.UI;

public sealed partial class UICanvas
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
        SetImage(element, texture.Handle, nameof(texture));
    }

    /// <summary>
    /// Stop showing the image <paramref name="element"/> was handed, so it
    /// draws what its document says again. An element that was handed none is
    /// left as it is.
    /// </summary>
    /// <exception cref="ArgumentException">
    /// The element is not a live element of this canvas.
    /// </exception>
    public void ClearImage(UiElementId element) => SetImage(element, 0, nameof(element));

    private void SetImage(UiElementId element, ulong texture, string parameter)
    {
        if (element.IsNone)
            throw new ArgumentException("An image must be shown in an element.", nameof(element));
        EntityGuards.EnsureAlive(Entity.Inner);
        StatusCode status = NativeMethods.acacia_ui_element_render_texture_set(
            Entity.Inner, element.Slot, element.Generation, texture);
        if (status == StatusCode.InvalidArgument)
            throw new ArgumentException(
                NativeErrors.Describe("The element cannot show this image", status), parameter);
        ThrowIfFailed(status, "Failed to set a UICanvas element image");
    }
}
