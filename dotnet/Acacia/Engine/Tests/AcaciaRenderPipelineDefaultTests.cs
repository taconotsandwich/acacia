using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AcaciaRenderPipelineDefaultTests
{
    [Fact]
    public void DefaultPipelineHelpers_BuildPayloadsForTheirPromisedDimensions()
    {
        var forward = TestDataPayload.DecodeTable(
            AcaciaRendererAsset3D.CreateForwardDefaultConfigPayload());
        var forwardPlus = TestDataPayload.DecodeTable(
            AcaciaRendererAsset3D.CreateForwardPlusDefaultConfigPayload());
        var deferred = TestDataPayload.DecodeTable(
            AcaciaRendererAsset3D.CreateDeferredDefaultConfigPayload());
        var default2D = TestDataPayload.DecodeTable(
            AcaciaRendererAsset2D.CreateDefaultConfigPayload());

        Assert.Equal((long)AcaciaRendererPath.Forward, forward["rendering_path"]);
        Assert.Equal((long)AcaciaRendererPath.ForwardPlus, forwardPlus["rendering_path"]);
        Assert.Equal((long)AcaciaRendererPath.Deferred, deferred["rendering_path"]);
        foreach (var renderer in new[] { forward, forwardPlus, deferred })
            _ = TestDataPayload.Feature(renderer, AcaciaRenderFeatureIdValues.LightClusters);

        var renderer2D = new AcaciaRendererAsset2D();
        Assert.Equal(nameof(AcaciaRendererAsset2D), default2D["type"]);
        Assert.False(default2D.ContainsKey("rendering_path"));
        Assert.Equal(
            (double)renderer2D.IsometricAngle,
            Assert.IsType<double>(default2D["isometric_angle"]),
            5);
        _ = TestDataPayload.Feature(default2D, AcaciaRenderFeatureIdValues.Render2D);
        _ = TestDataPayload.Feature(default2D, AcaciaRenderFeatureIdValues.Composite);
        _ = TestDataPayload.Feature(default2D, AcaciaRenderFeatureIdValues.UiOverlay);
        _ = TestDataPayload.Feature(default2D, AcaciaRenderFeatureIdValues.UiWorldSpace);
    }
}
