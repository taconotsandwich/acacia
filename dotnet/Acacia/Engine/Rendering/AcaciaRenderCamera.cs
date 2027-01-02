#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Narrow per-camera view passed into script render feature pass declaration.</summary>
public sealed class AcaciaRenderCamera
{
    public AcaciaRenderCamera(int pixelWidth, int pixelHeight)
    {
        PixelWidth = pixelWidth;
        PixelHeight = pixelHeight;
    }

    public Entity? Entity { get; init; }
    public CameraSourceKind? Kind { get; init; }
    public bool IsMain { get; init; }
    public CameraViewport Viewport { get; init; } = CameraViewport.Full;
    public int PixelWidth { get; }
    public int PixelHeight { get; }
    public RenderLayerMask CullingMask { get; init; } = RenderLayerMask.All;
    public bool IsCapture { get; init; }
    public CameraClearMode ClearMode { get; init; } = CameraClearMode.Sky;

    /// <summary>The 2D or 3D renderer asset the camera draws with, or null when none is resolved.</summary>
    public AssetRef<AcaciaRendererAsset>? Renderer { get; init; }
    internal int? FrameIndex { get; init; }
}
