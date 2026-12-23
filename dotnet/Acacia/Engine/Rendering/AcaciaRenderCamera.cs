#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Narrow per-camera view passed into script render feature pass declaration.</summary>
public sealed class AcaciaRenderCamera
{
    public AcaciaRenderCamera(uint pixelWidth, uint pixelHeight)
    {
        PixelWidth = pixelWidth;
        PixelHeight = pixelHeight;
    }

    public Entity? Entity { get; init; }
    public CameraSourceKind? Kind { get; init; }
    public bool IsMain { get; init; }
    public CameraViewport Viewport { get; init; } = CameraViewport.Full;
    public uint PixelWidth { get; }
    public uint PixelHeight { get; }
    public RenderLayerMask CullingMask { get; init; } = RenderLayerMask.All;
    public bool IsCapture { get; init; }
    public CameraClearMode ClearMode { get; init; } = CameraClearMode.Sky;
    public AssetId? Renderer { get; init; }
    internal int? FrameIndex { get; init; }
}
