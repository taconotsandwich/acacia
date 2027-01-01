#nullable enable
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Tests;

public sealed class CustomOutlineFeatureAsset : AcaciaRenderFeatureAsset
{
    public Color Tint { get; set; } = Color.White;
    public bool Active { get; init; } = true;
    public int AddPassesCallCount { get; private set; }
    public int AddFramePassesCallCount { get; private set; }
    public AcaciaRenderCamera? LastCamera { get; private set; }

    public override bool IsActive => Active;

    protected override void AddPasses(RenderGraph graph, RenderGraphContext context)
    {
        AddPassesCallCount++;
        LastCamera = context.Camera;

        if (graph.CameraColor() is not { } color)
            return;
        GraphTextureHandle? depth = graph.CameraDepth();

        graph.AddRasterPass("custom_outline", pass =>
        {
            pass.WriteColor(color);
            if (depth is { } depthHandle)
                pass.ReadDepth(depthHandle);
            pass.DrawRendererList(
                new RendererListDesc(new MaterialPassTag("outline")) { CullingMask = context.Camera?.CullingMask }
            );
        });

        GraphTextureHandle tinted = graph.CreateTexture(
            new GraphTextureDesc("outline_tinted", TextureFormat.Rgba16Float)
        );
        graph.AddRasterPass("outline_tint", pass =>
        {
            pass.ReadTexture(color);
            pass.WriteColor(tinted);
            pass.Blit(new BlitDesc(color, tinted) { Tint = Tint.ToLinear() });
        });
        graph.PublishSceneColor(tinted);
    }

    protected override void AddFramePasses(RenderGraph graph, RenderGraphContext context)
    {
        AddFramePassesCallCount++;
    }
}
