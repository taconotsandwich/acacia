namespace Acacia.Engine.UI;

public enum CanvasScaleMode : byte
{
    ConstantPixelSize = 0,
    ScaleWithScreenSize = 1,

    /// <summary>
    /// A CSS pixel is 1/96 inch on the monitor the canvas is drawn on; a
    /// monitor that reports no density keeps one CSS pixel per logical pixel.
    /// </summary>
    ConstantPhysicalSize = 2,
}
