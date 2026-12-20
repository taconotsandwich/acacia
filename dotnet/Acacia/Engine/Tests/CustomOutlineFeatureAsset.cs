#nullable enable
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Tests;

public sealed class CustomOutlineFeatureAsset : AcaciaRenderFeatureAsset
{
    public Color Tint { get; set; } = Color.White;
    public int AddPassesCallCount { get; private set; }
    public AcaciaRenderCamera? LastCamera { get; private set; }

    protected override void AddPasses(AcaciaRenderPasses passes, AcaciaRenderCamera camera)
    {
        AddPassesCallCount++;
        LastCamera = camera;
        passes
            .DrawMaterialPass(
                new DrawMaterialPass(new MaterialPassTag("outline"), AcaciaRenderTarget.CameraColor)
                {
                    Name = "custom_outline",
                    Depth = AcaciaRenderTarget.CameraDepth,
                    CullingMask = camera.CullingMask,
                }
            )
            .Blit(
                new BlitPass(AcaciaRenderTarget.CameraColor, AcaciaRenderTarget.Named("outline_tinted"))
                {
                    Name = "outline_tint",
                    Tint = Tint,
                    PublishSceneColor = true,
                }
            );
    }
}
