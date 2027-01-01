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
        var forward = TestDataPayload.DecodeTable(AcaciaRenderer3DAsset.CreateForwardDefaultConfigPayload());
        var forwardPlus = TestDataPayload.DecodeTable(AcaciaRenderer3DAsset.CreateForwardPlusDefaultConfigPayload());
        var deferred = TestDataPayload.DecodeTable(AcaciaRenderer3DAsset.CreateDeferredDefaultConfigPayload());
        var default2D = TestDataPayload.DecodeTable(AcaciaRenderer2DAsset.CreateDefaultConfigPayload());

        Assert.Equal((long)RenderingPath.Forward, forward["rendering_path"]);
        Assert.Equal((long)RenderingPath.ForwardPlus, forwardPlus["rendering_path"]);
        Assert.Equal((long)RenderingPath.Deferred, deferred["rendering_path"]);
        foreach (var renderer in new[] { forward, forwardPlus, deferred })
            _ = TestDataPayload.Feature(renderer, AcaciaRenderFeatureIdValues.LightClusters);

        var renderer2D = new AcaciaRenderer2DAsset();
        Assert.Equal(AcaciaRenderer2DAsset.CatalogKey, default2D["type"]);
        Assert.False(default2D.ContainsKey("rendering_path"));
        var settings2D = TestDataPayload.Table(default2D, "settings");
        Assert.Equal((double)renderer2D.IsometricAngle, Assert.IsType<double>(settings2D["isometric_angle"]), 5);
        Assert.Equal((long)renderer2D.PixelSnapMode, Assert.IsType<long>(settings2D["pixel_snap_mode"]));
        Assert.Equal((long)renderer2D.UpscaleFilter, Assert.IsType<long>(settings2D["upscale_filter"]));
        _ = TestDataPayload.Feature(default2D, AcaciaRenderFeatureIdValues.Sprites);
        _ = TestDataPayload.Feature(default2D, AcaciaRenderFeatureIdValues.Composite);
        _ = TestDataPayload.Feature(default2D, AcaciaRenderFeatureIdValues.UIOverlay);
        _ = TestDataPayload.Feature(default2D, AcaciaRenderFeatureIdValues.UIWorldSpace);
    }
}
