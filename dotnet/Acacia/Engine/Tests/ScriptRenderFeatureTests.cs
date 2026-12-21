#nullable enable
using System.Buffers.Binary;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Post;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ScriptRenderFeatureTests
{
    [Fact]
    public void RenderPassEvent_RoundTripsByNameAndMatchesBuiltInOrder()
    {
        RenderPassEvent[] all = Enum.GetValues<RenderPassEvent>();
        Assert.Equal(18, all.Length);
        Assert.Equal(RenderPassEvent.BeforeRendering, all[0]);
        Assert.Equal(RenderPassEvent.AfterRendering, all[^1]);

        foreach (RenderPassEvent value in all)
        {
            string name = value.ToString();
            Assert.True(Enum.TryParse<RenderPassEvent>(name, out var parsed));
            Assert.Equal(value, parsed);
        }
    }

    [Fact]
    public void AcaciaRenderFeatureAsset_DefaultsEventAndOrderToNullAndSerializesInPayload()
    {
        var bloom = new AcaciaBloomFeatureAsset();
        Assert.Null(bloom.Event);
        Assert.Null(bloom.Order);

        bloom.Event = RenderPassEvent.PostProcessing;
        bloom.Order = 50;
        Assert.Equal(RenderPassEvent.PostProcessing, bloom.Event);
        Assert.Equal(50, bloom.Order);
        Assert.Throws<ArgumentOutOfRangeException>(() => bloom.Event = (RenderPassEvent)999);
    }

    [Fact]
    public void MaterialPassTag_ExposesBuiltInConstantsAndOpenCustomTags()
    {
        Assert.Equal(5, MaterialPassTag.BuiltIn.Count);
        Assert.Equal("opaque", MaterialPassTag.Opaque.Name);
        Assert.Equal("transparent", MaterialPassTag.Transparent.Name);
        Assert.Equal("shadow", MaterialPassTag.Shadow.Name);
        Assert.Equal("depth_only", MaterialPassTag.DepthOnly.Name);
        Assert.Equal("ui", MaterialPassTag.UI.Name);
        Assert.Equal(MaterialPassTag.Opaque, default);
        Assert.All(MaterialPassTag.BuiltIn, tag => Assert.True(tag.IsBuiltIn));

        Assert.True(MaterialPassTag.Opaque.DefaultDepthWrite);
        Assert.True(MaterialPassTag.Shadow.DefaultDepthWrite);
        Assert.True(MaterialPassTag.DepthOnly.DefaultDepthWrite);
        Assert.False(MaterialPassTag.Transparent.DefaultDepthWrite);
        Assert.False(MaterialPassTag.UI.DefaultDepthWrite);

        var custom = new MaterialPassTag("outline");
        Assert.Equal("outline", custom.Name);
        Assert.False(custom.IsBuiltIn);
        Assert.True(custom.DefaultDepthWrite);
        Assert.Equal(new MaterialPassTag("outline"), custom);
        Assert.NotEqual(MaterialPassTag.Opaque, custom);
    }

    [Fact]
    public void AcaciaRenderTarget_ExposesBuiltInsAndNamedLookup()
    {
        Assert.True(AcaciaRenderTarget.CameraColor.IsBuiltIn);
        Assert.True(AcaciaRenderTarget.CameraDepth.IsBuiltIn);
        Assert.True(AcaciaRenderTarget.CameraLdr.IsBuiltIn);
        Assert.True(AcaciaRenderTarget.FrameOutput.IsBuiltIn);
        Assert.Equal("camera_color", AcaciaRenderTarget.CameraColor.Name);
        Assert.Equal("camera_depth", AcaciaRenderTarget.CameraDepth.Name);
        Assert.Equal("camera_ldr", AcaciaRenderTarget.CameraLdr.Name);
        Assert.Equal("frame_output", AcaciaRenderTarget.FrameOutput.Name);

        var named = AcaciaRenderTarget.Named("albedo");
        Assert.False(named.IsBuiltIn);
        Assert.Equal("albedo", named.Name);
        Assert.Equal(AcaciaRenderTarget.Named("albedo"), named);
        Assert.Throws<ArgumentException>(() => AcaciaRenderTarget.Named("   "));
    }

    [Fact]
    public void AcaciaRenderPasses_EncodesVersionedHeaderAndRejectsInvalidDescriptors()
    {
        var passes = new AcaciaRenderPasses();
        Assert.True(passes.IsEmpty);
        passes
            .ClearTarget(new ClearTargetPass(AcaciaRenderTarget.CameraColor) { Name = "clear_pass", Color = Color.Red })
            .Blur(
                new BlurPass(AcaciaRenderTarget.CameraColor, AcaciaRenderTarget.Named("blurred"))
                {
                    Name = "blur_pass",
                    Sigma = 2.5f,
                    PublishSceneColor = true,
                }
            );
        Assert.Equal(2, passes.Count);
        Assert.False(passes.IsEmpty);

        byte[] bytes = passes.ToBytes();
        Assert.Equal((byte)'A', bytes[0]);
        Assert.Equal((byte)'R', bytes[1]);
        Assert.Equal((byte)'P', bytes[2]);
        Assert.Equal((byte)'B', bytes[3]);
        Assert.Equal(AcaciaRenderPasses.FormatVersion, BinaryPrimitives.ReadUInt16LittleEndian(bytes.AsSpan(4, 2)));
        Assert.Equal(0, BinaryPrimitives.ReadUInt16LittleEndian(bytes.AsSpan(6, 2)));
        Assert.Equal(2u, BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(8, 4)));

        var sameTargetBlit = new AcaciaRenderPasses().Blit(
            new BlitPass(AcaciaRenderTarget.CameraColor, AcaciaRenderTarget.CameraColor)
        );
        Assert.Throws<InvalidOperationException>(() => sameTargetBlit.ToBytes());

        var badSigma = new AcaciaRenderPasses().Blur(
            new BlurPass(AcaciaRenderTarget.CameraColor, AcaciaRenderTarget.Named("out")) { Sigma = -1.0f }
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => badSigma.ToBytes());
    }

    [Fact]
    public void CustomRenderFeatureSubclass_RecordsPassesAndIdentifiesAsScriptFeature()
    {
        var feature = new CustomOutlineFeatureAsset
        {
            Event = RenderPassEvent.AfterOpaques,
            Order = 15,
            Tint = Color.Yellow,
        };
        Assert.False(feature.IsNativeBacked);
        Assert.True(feature.IsScriptFeature);

        var camera = new AcaciaRenderCamera(1280, 720)
        {
            Kind = CameraSourceKind.Camera3D,
            IsMain = true,
            CullingMask = 0x3F,
            ClearMode = CameraClearMode.SolidColor,
        };
        var passes = new AcaciaRenderPasses();
        feature.RecordPasses(passes, camera);

        Assert.Equal(1, feature.AddPassesCallCount);
        Assert.Same(camera, feature.LastCamera);
        Assert.Equal(2, passes.Count);
        Assert.NotEmpty(passes.ToBytes());
    }

    [Fact]
    public void AcaciaRendererAsset_SubmitScriptFeaturePasses_RoundTripsNativePlacementAndRejectsBadBuffers()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "rendering.script-features",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_test_world_assemble_renderers",
                "acacia_renderer_get_feature_count",
                "acacia_renderer_get_feature_id",
                "acacia_render_pipeline_submit_script_feature_passes"
            )
        )
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.Equal(StatusCode.Ok, NativeTestFixtures.acacia_test_world_assemble_renderers(1));
            var renderer = new AcaciaRenderer3DAsset();
            var feature = new CustomOutlineFeatureAsset { Event = RenderPassEvent.AfterOpaques, Order = 20 };
            var camera = new AcaciaRenderCamera(640, 360) { Kind = CameraSourceKind.Camera3D, IsMain = true };

            renderer.SubmitScriptFeaturePasses(feature, camera);
            Assert.Equal(1, feature.AddPassesCallCount);

            var features = renderer.GetFeatures();
            Assert.Contains(features, info => info.Id == feature.FeatureId.Value && info.Enabled);

            // Reject a buffer with an unknown format version cleanly without crashing.
            byte[] badVersion = [(byte)'A', (byte)'R', (byte)'P', (byte)'B', 0, 0, 0, 0, 0, 0, 0, 0];
            BinaryPrimitives.WriteUInt16LittleEndian(
                badVersion.AsSpan(4, 2),
                (ushort)(AcaciaRenderPasses.FormatVersion + 1)
            );
            byte[] idBytes = System.Text.Encoding.UTF8.GetBytes("csharp::BadVersion");
            byte[] eventBytes = System.Text.Encoding.UTF8.GetBytes("AfterOpaques");
            unsafe
            {
                fixed (byte* idPtr = idBytes)
                fixed (byte* eventPtr = eventBytes)
                fixed (byte* passesPtr = badVersion)
                {
                    var status = NativeMethods.acacia_render_pipeline_submit_script_feature_passes(
                        (uint)CameraSourceKind.Camera3D,
                        IntPtr.Zero,
                        (IntPtr)idPtr,
                        idBytes.Length,
                        (IntPtr)eventPtr,
                        eventBytes.Length,
                        0,
                        0,
                        (IntPtr)passesPtr,
                        badVersion.Length
                    );
                    Assert.Equal(StatusCode.InvalidArgument, status);
                }
            }
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
