#nullable enable
using System.Numerics;
using Acacia.Engine.Compute;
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
    public void AcaciaRenderFeatureAsset_DefaultsEventAndOrderToNullAndExposesUnifiedMetadata()
    {
        var bloom = new AcaciaBloomFeatureAsset();
        Assert.Null(bloom.Event);
        Assert.Null(bloom.Order);
        Assert.True(bloom.IsActive);
        Assert.True(bloom.InCapture);
        Assert.Equal(RenderingPaths.All, bloom.RenderingPaths);
        Assert.False(bloom.Jitter);
        Assert.False(bloom.ReadsMotion);
        Assert.False(bloom.DrawnOnDemand);
        Assert.False(bloom.DrawsOncePerFrame);

        bloom.Event = RenderPassEvent.PostProcessing;
        bloom.Order = 50;
        Assert.True(bloom.IsEnabledAndActive);
        bloom.Enabled = false;
        Assert.Equal(RenderPassEvent.PostProcessing, bloom.Event);
        Assert.Equal(50, bloom.Order);
        Assert.True(bloom.IsActive);
        Assert.False(bloom.IsEnabledAndActive);
        Assert.Throws<ArgumentOutOfRangeException>(() => bloom.Event = (RenderPassEvent)999);
    }

    [Fact]
    public void AFeature_DrawsWhileItIsBothEnabledAndActive()
    {
        foreach (bool enabled in new[] { false, true })
        foreach (bool active in new[] { false, true })
        {
            var feature = new CustomOutlineFeatureAsset { Enabled = enabled, Active = active };
            Assert.Equal(enabled && active, feature.IsEnabledAndActive);
        }

        var outline = new CustomOutlineFeatureAsset();
        Assert.Equal(typeof(CustomOutlineFeatureAsset).FullName, outline.Name);
        Assert.Equal("Bloom", new AcaciaBloomFeatureAsset().Name);
    }

    [Fact]
    public void RenderingPaths_TracksSupportedPaths()
    {
        Assert.False(RenderingPaths.None.Contains(RenderingPath.Forward));
        Assert.True(RenderingPaths.All.Contains(RenderingPath.Forward));
        Assert.True(RenderingPaths.All.Contains(RenderingPath.ForwardPlus));
        Assert.True(RenderingPaths.All.Contains(RenderingPath.Deferred));

        var forwardOnly = RenderingPaths.Only(RenderingPath.Forward);
        Assert.True(forwardOnly.Contains(RenderingPath.Forward));
        Assert.False(forwardOnly.Contains(RenderingPath.Deferred));

        var combined = forwardOnly.With(RenderingPath.Deferred);
        Assert.True(combined.Contains(RenderingPath.Forward));
        Assert.False(combined.Contains(RenderingPath.ForwardPlus));
        Assert.True(combined.Contains(RenderingPath.Deferred));
    }

    [Fact]
    public void MaterialPassTag_ExposesBuiltInConstantsAndOpenCustomTags()
    {
        Assert.Equal(6, MaterialPassTag.BuiltIn.Count);
        Assert.Equal("opaque", MaterialPassTag.Opaque.Name);
        Assert.Equal("transparent", MaterialPassTag.Transparent.Name);
        Assert.Equal("shadow", MaterialPassTag.Shadow.Name);
        Assert.Equal("depth_only", MaterialPassTag.DepthOnly.Name);
        Assert.Equal("ui", MaterialPassTag.UI.Name);
        Assert.Equal("sprite", MaterialPassTag.Sprite.Name);
        Assert.Equal(MaterialPassTag.Opaque, default);
        Assert.All(MaterialPassTag.BuiltIn, tag => Assert.True(tag.IsBuiltIn));

        Assert.True(MaterialPassTag.Opaque.DefaultDepthWrite);
        Assert.True(MaterialPassTag.Shadow.DefaultDepthWrite);
        Assert.True(MaterialPassTag.DepthOnly.DefaultDepthWrite);
        Assert.False(MaterialPassTag.Transparent.DefaultDepthWrite);
        Assert.False(MaterialPassTag.UI.DefaultDepthWrite);
        Assert.False(MaterialPassTag.Sprite.DefaultDepthWrite);

        var custom = new MaterialPassTag("outline");
        Assert.Equal("outline", custom.Name);
        Assert.False(custom.IsBuiltIn);
        Assert.True(custom.DefaultDepthWrite);
        Assert.Equal(new MaterialPassTag("outline"), custom);
        Assert.NotEqual(MaterialPassTag.Opaque, custom);
    }

    [Fact]
    public void RenderGraph_ValidatesDescriptorsAndHandles()
    {
        var graph = RenderGraph.CreateRecording();
        GraphTextureHandle color = graph.CameraColor()!.Value;
        Assert.True(color.IsValid);
        Assert.False(GraphTextureHandle.Invalid.IsValid);
        Assert.False(GraphBufferHandle.Invalid.IsValid);

        GraphTextureHandle temp = graph.CreateTexture(
            new GraphTextureDesc("temp_depth", TextureFormat.Depth32Float)
            {
                Size = new GraphTextureSize.Fixed(128, 128),
            }
        );
        Assert.True(temp.IsValid);
        Assert.Equal(temp, graph.Texture("temp_depth"));

        GraphBufferHandle buf = graph.CreateBuffer(new GraphBufferDesc("scratch", 256));
        Assert.True(buf.IsValid);

        Assert.Throws<RenderGraphException>(() =>
            graph.AddRasterPass("same_blit", pass => pass.Blit(new BlitDesc(color, color)))
        );
        Assert.Throws<RenderGraphException>(() =>
            graph.AddRasterPass("bad_blur", pass => pass.Blur(new BlurDesc(color, temp, -1.0f)))
        );
    }

    [Fact]
    public void RenderGraphException_IsAnInvalidOperationThatNamesItsError()
    {
        var graph = RenderGraph.CreateRecording();

        Assert.Equal(RenderGraphError.InvalidSize, Refused(() => graph.CreateBuffer(new("empty", 0))));
        Assert.Equal(RenderGraphError.InvalidSize, Refused(() => graph.CreateBuffer(new("negative", -1))));
        Assert.Equal(RenderGraphError.InvalidMipLevels, Refused(() => graph.CreateTexture(Texture(mipLevels: -1))));
        Assert.Equal(RenderGraphError.InvalidSampleCount, Refused(() => graph.CreateTexture(Texture(samples: -1))));
        Assert.Equal(RenderGraphError.InvalidDimensions, Refused(() => graph.CreateTexture(Texture(width: -1))));
        Assert.Equal(RenderGraphError.InvalidDimensions, Refused(() => graph.CreateTexture(Texture(height: 0))));

        static GraphTextureDesc Texture(int mipLevels = 1, int samples = 1, int width = 8, int height = 8) =>
            new("texture", TextureFormat.Rgba16Float)
            {
                MipLevels = mipLevels,
                SampleCount = samples,
                Size = new GraphTextureSize.Fixed(width, height),
            };

        static RenderGraphError Refused(Action create)
        {
            InvalidOperationException failure = Assert.ThrowsAny<InvalidOperationException>(create);
            return Assert.IsType<RenderGraphException>(failure).Error;
        }
    }

    [Fact]
    public void GraphDescriptors_ThatNothingWasSetOnHoldTheRustDefaults()
    {
        Assert.Equal(Vector4.One, default(BlitDesc).Tint);
        Assert.Null(default(BlitDesc).Material);
        Assert.Equal(1, default(DrawMeshDesc).InstanceCount);
        Assert.Equal(PrimitiveTopology.TriangleList, default(DrawMeshDesc).Topology);
        Assert.Equal(PrimitiveTopology.TriangleList, default);
        Assert.Equal(RenderSortCriteria.CommonOpaque, default);
        Assert.Equal(RenderSortCriteria.CommonOpaque, new RendererListDesc(MaterialPassTag.Opaque).SortCriteria);
        Assert.Null(default(ClearDesc).Color);

        var texture = new GraphTextureDesc("texture", TextureFormat.Rgba16Float);
        Assert.Equal((1, 1), (texture.MipLevels, texture.SampleCount));
        Assert.Equal(new GraphTextureSize.ViewportRelative(1.0f), texture.Size);

        var untinted = new BlitDesc(default, default) { Tint = Vector4.Zero };
        Assert.Equal(Vector4.Zero, untinted.Tint);
    }

    [Fact]
    public void DrawMesh_TakesAMeshAndAMaterial()
    {
        var graph = RenderGraph.CreateRecording();
        var mesh = new AssetRef<MeshAsset>(new AssetId(Guid.NewGuid()));
        var material = new AssetRef<MaterialAsset>(new AssetId(Guid.NewGuid()));
        var desc = new DrawMeshDesc(mesh, material, Matrix4x4.Identity);
        Assert.Equal((MeshRef)mesh, desc.Mesh);
        Assert.Equal(material, desc.Material);

        graph.AddRasterPass("draw", pass => pass.DrawMesh(desc));
        Refuses(RenderGraphError.InvalidHandle, new DrawMeshDesc(MeshRef.Empty, material, Matrix4x4.Identity));
        Refuses(RenderGraphError.InvalidHandle, new DrawMeshDesc(mesh, default, Matrix4x4.Identity));
        Refuses(RenderGraphError.InvalidInstanceCount, desc with { InstanceCount = 0 });
        Refuses(RenderGraphError.InvalidInstanceCount, desc with { InstanceCount = -1 });
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            graph.AddRasterPass("submesh", pass => pass.DrawMesh(desc with { SubmeshIndex = -1 }))
        );

        void Refuses(RenderGraphError error, DrawMeshDesc refused)
        {
            var failure = Assert.Throws<RenderGraphException>(() =>
                graph.AddRasterPass("refused", pass => pass.DrawMesh(refused))
            );
            Assert.Equal(error, failure.Error);
        }
    }

    [Fact]
    public void ComputePass_DispatchTakesAKernelOfItsOwnShaderAndPositiveGroups()
    {
        var shader = ComputeShader.WrapBorrowed(123);
        var kernel = new ComputeKernel(123, 2);
        var foreign = new ComputeKernel(456, 2);
        var graph = RenderGraph.CreateRecording();

        var desc = new ComputeDispatchDesc(shader, kernel, 4, 2, 1);
        Assert.Equal(kernel, desc.Kernel);
        graph.AddComputePass("good", pass => pass.Dispatch(desc));

        Refuses(RenderGraphError.ForeignKernel, new ComputeDispatchDesc(shader, foreign, 1, 1, 1));
        Refuses(RenderGraphError.ForeignKernel, new ComputeDispatchDesc(shader, default, 1, 1, 1));
        Refuses(RenderGraphError.InvalidWorkgroups, new ComputeDispatchDesc(shader, kernel, 0, 1, 1));
        Refuses(RenderGraphError.InvalidWorkgroups, new ComputeDispatchDesc(shader, kernel, 1, 1, -1));
        Assert.Throws<ArgumentNullException>(() => new ComputeDispatchDesc(null!, kernel, 1, 1, 1));

        void Refuses(RenderGraphError error, ComputeDispatchDesc refused)
        {
            var failure = Assert.Throws<RenderGraphException>(() =>
                graph.AddComputePass($"bad_{error}", pass => pass.Dispatch(refused))
            );
            Assert.Equal(error, failure.Error);
        }
    }

    [Fact]
    public void RenderGraph_ImportTexture_AcceptsOwnedRenderTextureOnlyAndValidatesInputs()
    {
        var overloads = typeof(RenderGraph)
            .GetMethods(System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance)
            .Where(method => method.Name == nameof(RenderGraph.ImportTexture))
            .ToArray();
        var single = Assert.Single(overloads);
        Assert.Equal(
            [typeof(string), typeof(RuntimeRenderTexture)],
            single.GetParameters().Select(p => p.ParameterType)
        );

        var graph = RenderGraph.CreateRecording();
        var rt = RuntimeRenderTexture.WrapBorrowed(42);
        Assert.Throws<ArgumentNullException>(() => graph.ImportTexture(null!, rt));
        Assert.Throws<ArgumentNullException>(() => graph.ImportTexture("ext", null!));
        Assert.Throws<RenderGraphException>(() => graph.ImportTexture("   ", rt));

        GraphTextureHandle imported = graph.ImportTexture("ext_rt", rt);
        Assert.True(imported.IsValid);
        Assert.Equal(imported, graph.Texture("ext_rt"));

        rt.Dispose();
        Assert.Throws<ObjectDisposedException>(() => graph.ImportTexture("disposed_rt", rt));
    }

    [Fact]
    public void CustomRenderFeatureSubclass_RecordsRenderGraphPassesAndIdentifiesAsScriptFeature()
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
            CullingMask = new RenderLayerMask(0x3F),
            ClearMode = CameraClearMode.SolidColor,
        };
        var graph = RenderGraph.CreateRecording();
        var context = new RenderGraphContext(camera, 1, false, null, null, 1280, 720, 1);
        feature.RecordPasses(graph, context);
        feature.RecordFramePasses(graph, context);

        Assert.Equal(1, feature.AddPassesCallCount);
        Assert.Equal(1, feature.AddFramePassesCallCount);
        Assert.Same(camera, feature.LastCamera);
        Assert.Equal(2, graph.RecordedPasses.Count);
        Assert.Equal("custom_outline", graph.RecordedPasses[0].Name);
        Assert.Equal("outline_tint", graph.RecordedPasses[1].Name);
        Assert.Equal(graph.Texture("outline_tinted"), graph.CameraColor());
    }

    [Fact]
    public void AcaciaRendererAsset_RegisterScriptFeature_RoundTripsNativePlacementAndRejectsInvalidFlags()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "rendering.script-features",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_test_world_assemble_renderers",
                "acacia_renderer_get_feature_count",
                "acacia_renderer_get_feature_id",
                "acacia_render_feature_register"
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

            renderer.RegisterScriptFeature(feature);

            var features = renderer.GetFeatures();
            Assert.Contains(features, info => info.Id == feature.FeatureId.Value && info.Enabled);

            // Reject unknown metadata flags cleanly without crashing.
            byte[] idBytes = System.Text.Encoding.UTF8.GetBytes("csharp::BadFlags");
            byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes("BadFlags");
            byte[] eventBytes = System.Text.Encoding.UTF8.GetBytes("AfterOpaques");
            unsafe
            {
                fixed (byte* idPtr = idBytes)
                fixed (byte* namePtr = nameBytes)
                fixed (byte* eventPtr = eventBytes)
                {
                    var status = NativeMethods.acacia_render_feature_register(
                        (uint)CameraSourceKind.Camera3D,
                        IntPtr.Zero,
                        (IntPtr)idPtr,
                        idBytes.Length,
                        (IntPtr)namePtr,
                        nameBytes.Length,
                        IntPtr.Zero,
                        0,
                        (IntPtr)eventPtr,
                        eventBytes.Length,
                        0,
                        1u << 30,
                        RenderingPaths.All.Bits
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
