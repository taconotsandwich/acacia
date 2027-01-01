using System.Numerics;
using Acacia.Engine.Cloth;
using Acacia.Engine.Compute;
using Acacia.Engine.Lighting3D;
using Acacia.Engine.Post;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.UI;
using Acacia.Engine.Window;
using Xunit;
using Color = Acacia.Engine.Mathematics.Color;

namespace Acacia.Engine.Tests;

public class RenderingApiValidationTests
{
    [Fact]
    public void RenderTexture_RejectsInvalidFormatBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new RenderTextureDescriptor(16, 16, (TextureFormat)255));
        Assert.Throws<ArgumentOutOfRangeException>(() => new RuntimeRenderTexture(16, 16, (TextureFormat)255));
        foreach (
            var format in new[]
            {
                TextureFormat.Rgba8Unorm,
                TextureFormat.Rg8Unorm,
                TextureFormat.R8Unorm,
                TextureFormat.Rg16Float,
                TextureFormat.Depth32Float,
                TextureFormat.Depth24Plus,
                TextureFormat.Depth24PlusStencil8,
            }
        )
        {
            Assert.Throws<ArgumentOutOfRangeException>(() => new RenderTextureDescriptor(16, 16, format));
            Assert.Throws<ArgumentOutOfRangeException>(() => new RuntimeRenderTexture(16, 16, format));
        }
    }

    [Fact]
    public void Texture_RejectsInvalidEnumsBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new RuntimeTexture(16, 16, (TextureFormat)255));
        foreach (
            var format in new[]
            {
                TextureFormat.Rgba32Float,
                TextureFormat.Rg11B10Ufloat,
                TextureFormat.Depth32Float,
                TextureFormat.Depth24Plus,
                TextureFormat.Depth24PlusStencil8,
            }
        )
        {
            Assert.Throws<ArgumentOutOfRangeException>(() => new RuntimeTexture(16, 16, format));
        }

        var texture = RuntimeTexture.WrapBorrowed(1);
        Assert.Throws<ArgumentOutOfRangeException>(() => texture.SetFilterMode((TextureFilterMode)255));
        Assert.Throws<ArgumentOutOfRangeException>(() => texture.SetWrapMode((TextureWrapMode)255));
    }

    [Fact]
    public void MaterialOverrides_AreMadeOncePerRendererOverItsEntity()
    {
        Entity entity = TestEntity(94);
        var mesh = new MeshRenderer(entity);
        var skinned = new SkinnedMeshRenderer(entity);
        var billboard = new BillboardRenderer(TestEntity(95));
        var decal = new Decal(TestEntity(96));

        Assert.Same(mesh.MaterialOverrides, mesh.MaterialOverrides);
        Assert.Same(skinned.MaterialOverrides, skinned.MaterialOverrides);
        Assert.Same(billboard.MaterialOverrides, billboard.MaterialOverrides);
        Assert.Same(decal.MaterialOverrides, decal.MaterialOverrides);
        Assert.Equal(entity, mesh.MaterialOverrides.Entity);
        Assert.Equal(entity, skinned.MaterialOverrides.Entity);
        Assert.Equal(TestEntity(95), billboard.MaterialOverrides.Entity);
        Assert.Equal(TestEntity(96), decal.MaterialOverrides.Entity);
    }

    [Fact]
    public void RendererMaterialSlot_RoundTripsAGuidThroughTheReference()
    {
        Guid id = Guid.NewGuid();

        AssetRef<MaterialAsset> reference = AssetRef<MaterialAsset>.From(id);
        Assert.False(reference.IsEmpty);
        Assert.Equal(id, reference.Id.Value);
    }

    [Fact]
    public void MeshRenderer3D_RejectsEmptyMaterialAndInvalidShadowModeBeforeNativeCall()
    {
        var renderer = new MeshRenderer(TestEntity(91));

        Assert.Throws<ArgumentException>(() => renderer.Material = AssetRef<MaterialAsset>.Empty);
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.ShadowCastingMode = (ShadowCastingMode)255);
    }

    [Fact]
    public void BillboardRenderer_RejectsEmptyMaterialBeforeNativeCall()
    {
        var renderer = new BillboardRenderer(TestEntity(92));

        Assert.Throws<ArgumentException>(() => renderer.Material = AssetRef<MaterialAsset>.Empty);
    }

    [Fact]
    public void SkinnedMeshRenderer3D_RejectsEmptyMaterialAndInvalidShadowModeBeforeNativeCall()
    {
        var renderer = new SkinnedMeshRenderer(TestEntity(93));

        Assert.Throws<ArgumentException>(() => renderer.Material = AssetRef<MaterialAsset>.Empty);
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.ShadowCastingMode = (ShadowCastingMode)255);
    }

    [Fact]
    public void ComputeBuffer_RejectsInvalidTypeBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new ComputeBuffer(1, 16, (ComputeBufferType)255));
        Assert.Throws<ArgumentOutOfRangeException>(() => new ComputeBuffer(int.MaxValue, 2));
        GC.Collect();
        GC.WaitForPendingFinalizers();
    }

    [Fact]
    public void ComputeBuffer_DataAccessRequiresExactElementShapeBeforeNativeCall()
    {
        var buffer = ComputeBuffer.WrapBorrowed(123, count: 2, stride: sizeof(int));

        Assert.Equal(8, buffer.ByteLength);
        Assert.Equal(2, buffer.Count);
        Assert.Equal(sizeof(int), buffer.Stride);
        Assert.Equal(ComputeBufferType.Default, buffer.BufferType);

        Assert.Throws<ArgumentException>(() => buffer.SetData<byte>(new byte[8]));
        Assert.Throws<ArgumentException>(() => buffer.SetData<int>(new int[1]));
        Assert.Throws<ArgumentException>(() => buffer.GetData<int>(new int[1]));
        Assert.Throws<ArgumentException>(() => buffer.GetData<byte>(new byte[8]));
    }

    [Fact]
    public void ComputeShader_RejectsInvalidManagedInputsBeforeNativeCall()
    {
        var shader = ComputeShader.WrapBorrowed(123);

        Assert.Throws<ArgumentException>(() => shader.FindKernel(""));
        Assert.Throws<ArgumentException>(() => shader.FindKernel(" "));
        Assert.Throws<ArgumentException>(() => shader.TryFindKernel("", out _));
        Assert.Throws<ArgumentException>(() => shader.SetInt(" ", 1));
        Assert.Throws<ArgumentException>(() => shader.SetFloat("", 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => shader.SetFloat("value", float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            shader.SetVector("value", new Vector4(0f, 1f, float.PositiveInfinity, 1f))
        );
        Assert.Throws<ArgumentNullException>(() => shader.SetBuffer("buffer", null!));
        Assert.Throws<ArgumentException>(() => shader.SetTexture("", TextureRef.Empty));
        Assert.Throws<ArgumentNullException>(() => shader.SetStorageTexture("storage", null!));
        Assert.Throws<ArgumentException>(() => shader.SetStorageTexture("", RuntimeRenderTexture.WrapBorrowed(1)));
        Assert.Throws<ArgumentOutOfRangeException>(() => shader.Dispatch(-1, 1, 1, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => shader.Dispatch(0, 0, 1, 1));
    }

    [Fact]
    public void ComputeShader_DispatchIndirectRejectsArgumentsThatCannotHoldThreeCountsBeforeNativeCall()
    {
        var shader = ComputeShader.WrapBorrowed(123);
        var args = ComputeBuffer.WrapBorrowed(456, count: 4, stride: sizeof(uint), ComputeBufferType.IndirectArguments);
        var plain = ComputeBuffer.WrapBorrowed(789, count: 4, stride: sizeof(uint));

        Assert.Throws<ArgumentOutOfRangeException>(() => shader.DispatchIndirect(-1, args));
        Assert.Throws<ArgumentNullException>(() => shader.DispatchIndirect(0, null!));
        Assert.Throws<ArgumentException>(() => shader.DispatchIndirect(0, plain));
        Assert.Throws<ArgumentOutOfRangeException>(() => shader.DispatchIndirect(0, args, 2));
        Assert.Throws<ArgumentOutOfRangeException>(() => shader.DispatchIndirect(0, args, 8));
        Assert.Throws<ArgumentOutOfRangeException>(() => shader.DispatchIndirect(0, args, uint.MaxValue - 3));

        shader.Dispose();
        Assert.Throws<ObjectDisposedException>(() => shader.DispatchIndirect(0, args));
    }

    [Fact]
    public void AsyncGpuReadback_RejectsMismatchedReadbackShapeBeforeNativeCall()
    {
        var request = new GpuReadbackRequest(123, byteLength: 6);

        Assert.Throws<ArgumentException>(() => request.GetData<int>(new int[2]));
        Assert.Throws<ArgumentException>(() => request.GetData<int>(new List<int>()));
        Assert.Throws<ArgumentNullException>(() => request.GetData<short>((List<short>)null!));

        request.Dispose();
        Assert.False(request.Done);
        Assert.False(request.HasError);
        Assert.Throws<ObjectDisposedException>(() => request.GetData<short>(new short[3]));
        Assert.Throws<ObjectDisposedException>(() => request.GetData<short>(new List<short>()));

        Assert.Throws<ArgumentNullException>(() => AsyncGpuReadback.Request((RuntimeRenderTexture)null!));
        var rt = RuntimeRenderTexture.WrapBorrowed(456);
        rt.Dispose();
        Assert.Throws<ObjectDisposedException>(() => AsyncGpuReadback.Request(rt));
    }

    [Fact]
    public void Cloth_RejectsInvalidManagedInputsBeforeNativeCall()
    {
        var cloth = new Cloth.Cloth(TestEntity(124));

        Assert.Throws<ArgumentOutOfRangeException>(() => cloth.StretchStiffness = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => cloth.BendStiffness = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => cloth.Damping = 1.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => cloth.Friction = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => cloth.SelfCollisionDistance = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => cloth.WorldCollisionDistance = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => cloth.SolverFrequency = 0);
        Assert.Throws<ArgumentOutOfRangeException>(() => cloth.ExternalAcceleration = new Vector3(0f, float.NaN, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => cloth.Gravity = new Vector3(float.PositiveInfinity, 0f, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => new ClothSkinningCoefficient(-0.01f, 0f));
    }

    [Fact]
    public void AcaciaRendererAsset_RejectsInvalidTypedValues()
    {
        var renderer = new AcaciaRenderer3DAsset();
        var pipeline = new AcaciaRenderPipelineAsset();

        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.RenderingPath = (RenderingPath)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => pipeline.HdrFormat = (HdrRenderTargetFormat)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => pipeline.LdrFormat = (LdrRenderTargetFormat)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => pipeline.DepthFormat = (DepthRenderTargetFormat)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => pipeline.SampleCount = 3);
        Assert.Throws<ArgumentOutOfRangeException>(() => pipeline.MsaaSampleCount = (MsaaSampleCount)16);
        Assert.Throws<ArgumentOutOfRangeException>(() => pipeline.DefaultCamera3DExposureMode = (ExposureMode)255);
    }

    [Fact]
    public void Graphics_RefusesOptionsTheRendererCannotDraw()
    {
        foreach (float scale in new[] { 0f, -1f, float.NaN, float.PositiveInfinity })
            Assert.Throws<ArgumentOutOfRangeException>(() => Graphics.RenderScale = scale);
        foreach (float brightness in new[] { 0f, -1f, float.NaN, float.PositiveInfinity })
            Assert.Throws<ArgumentOutOfRangeException>(() => Graphics.Brightness = brightness);
        Assert.Throws<ArgumentOutOfRangeException>(() => Graphics.MsaaSampleCount = (MsaaSampleCount)16);
    }

    [Fact]
    public void Graphics_BlitRefusesNullEmptySameTargetAndDisposedDestinationBeforeNativeCall()
    {
        var dest = RuntimeRenderTexture.WrapBorrowed(42);
        Assert.Throws<ArgumentNullException>(() => Graphics.Blit(RuntimeTexture.WrapBorrowed(1), null!));
        Assert.Throws<ArgumentException>(() => Graphics.Blit(TextureRef.Empty, dest));
        Assert.Throws<ArgumentException>(() => Graphics.Blit(dest, dest));

        dest.Dispose();
        Assert.Throws<ObjectDisposedException>(() => Graphics.Blit(RuntimeTexture.WrapBorrowed(1), dest));
    }

    [Fact]
    public void AntiAliasing_ModeIsAStaticNullableModeThatRefusesUndefinedModes()
    {
        System.Reflection.PropertyInfo? property = typeof(AntiAliasing).GetProperty(nameof(AntiAliasing.Mode));
        Assert.NotNull(property);
        Assert.Equal(typeof(AntiAliasingMode?), property!.PropertyType);
        Assert.True(property.CanWrite);
        Assert.True(property.GetMethod!.IsStatic);
        Assert.Throws<ArgumentOutOfRangeException>(() => AntiAliasing.Mode = (AntiAliasingMode)9);
    }

    [Fact]
    public void Shadows_RefusesOptionsTheShadowMapsCannotHave()
    {
        Assert.Equal(ShadowsError.InvalidAtlasSize, Assert.Throws<ShadowsException>(() => Shadows.AtlasSize = 0).Error);
        Assert.Equal(
            ShadowsError.InvalidAtlasSize,
            Assert.Throws<ShadowsException>(() => Shadows.AtlasSize = -1).Error
        );
        Assert.Equal(
            ShadowsError.InvalidCascadeCount,
            Assert.Throws<ShadowsException>(() => Shadows.CascadeCount = 0).Error
        );
        Assert.Equal(
            ShadowsError.InvalidCascadeCount,
            Assert.Throws<ShadowsException>(() => Shadows.CascadeCount = 5).Error
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => Shadows.Quality = (ShadowQuality)9);
        Assert.Throws<ArgumentOutOfRangeException>(() => Shadows.Filter = (ShadowFilter)9);
    }

    [Theory]
    [InlineData(nameof(Shadows.Quality), typeof(ShadowQuality?))]
    [InlineData(nameof(Shadows.AtlasSize), typeof(int?))]
    [InlineData(nameof(Shadows.CascadeCount), typeof(int?))]
    [InlineData(nameof(Shadows.Filter), typeof(ShadowFilter?))]
    public void Shadows_OptionsAreStaticReadWriteProperties(string name, Type type)
    {
        System.Reflection.PropertyInfo? property = typeof(Shadows).GetProperty(name);
        Assert.NotNull(property);
        Assert.Equal(type, property!.PropertyType);
        Assert.True(property.CanWrite);
        Assert.True(property.GetMethod!.IsStatic);
    }

    [Fact]
    public void Graphics_OptionsAreStaticReadWriteProperties()
    {
        foreach (
            (string name, Type type) in new[]
            {
                (nameof(Graphics.RenderScale), typeof(float?)),
                (nameof(Graphics.MsaaSampleCount), typeof(MsaaSampleCount?)),
                (nameof(Graphics.Brightness), typeof(float)),
            }
        )
        {
            System.Reflection.PropertyInfo? property = typeof(Graphics).GetProperty(name);
            Assert.NotNull(property);
            Assert.Equal(type, property!.PropertyType);
            Assert.True(property.CanRead, name);
            Assert.True(property.CanWrite, name);
            Assert.True(property.GetMethod!.IsStatic, name);
        }

        foreach (
            (string name, Type type) in new[]
            {
                (nameof(Graphics.ActiveMsaaSampleCount), typeof(MsaaSampleCount?)),
                (nameof(Graphics.DeviceLimits), typeof(GraphicsDeviceLimits?)),
            }
        )
        {
            System.Reflection.PropertyInfo? property = typeof(Graphics).GetProperty(name);
            Assert.NotNull(property);
            Assert.Equal(type, property!.PropertyType);
            Assert.True(property.CanRead, name);
            Assert.False(property.CanWrite, name);
            Assert.True(property.GetMethod!.IsStatic, name);
        }
    }

    [Fact]
    public void GraphicsDeviceLimits_WireLayoutAndConversionMatchNativeStruct()
    {
        Assert.Equal(120, System.Runtime.InteropServices.Marshal.SizeOf<FfiGraphicsDeviceLimits>());
        Assert.Equal(
            0,
            System.Runtime.InteropServices.Marshal.OffsetOf<FfiGraphicsDeviceLimits>(
                nameof(FfiGraphicsDeviceLimits.MaxUniformBufferBindingSize)
            )
        );
        Assert.Equal(
            24,
            System.Runtime.InteropServices.Marshal.OffsetOf<FfiGraphicsDeviceLimits>(
                nameof(FfiGraphicsDeviceLimits.MaxTextureDimension1d)
            )
        );
        Assert.Equal(
            112,
            System.Runtime.InteropServices.Marshal.OffsetOf<FfiGraphicsDeviceLimits>(
                nameof(FfiGraphicsDeviceLimits.MaxComputeWorkgroupsPerDimension)
            )
        );

        var raw = new FfiGraphicsDeviceLimits
        {
            MaxUniformBufferBindingSize = 112,
            MaxStorageBufferBindingSize = 113,
            MaxBufferSize = 116,
            MaxTextureDimension1d = 101,
            MaxTextureDimension2d = 102,
            MaxTextureDimension3d = 103,
            MaxTextureArrayLayers = 104,
            MaxBindGroups = 105,
            MaxBindingsPerBindGroup = 106,
            MaxSampledTexturesPerShaderStage = 107,
            MaxSamplersPerShaderStage = 108,
            MaxStorageBuffersPerShaderStage = 109,
            MaxStorageTexturesPerShaderStage = 110,
            MaxUniformBuffersPerShaderStage = 111,
            MinUniformBufferOffsetAlignment = 114,
            MinStorageBufferOffsetAlignment = 115,
            MaxVertexBuffers = 117,
            MaxVertexAttributes = 118,
            MaxVertexBufferArrayStride = 119,
            MaxColorAttachments = 120,
            MaxComputeWorkgroupStorageSize = 121,
            MaxComputeWorkgroupSizeX = 122,
            MaxComputeWorkgroupSizeY = 123,
            MaxComputeWorkgroupSizeZ = 124,
            MaxComputeInvocationsPerWorkgroup = 125,
            MaxComputeWorkgroupsPerDimension = 126,
        };
        GraphicsDeviceLimits converted = GraphicsDeviceLimits.FromFfi(raw);
        Assert.Equal(101u, converted.MaxTextureDimension1D);
        Assert.Equal(102u, converted.MaxTextureDimension2D);
        Assert.Equal(103u, converted.MaxTextureDimension3D);
        Assert.Equal(104u, converted.MaxTextureArrayLayers);
        Assert.Equal(105u, converted.MaxBindGroups);
        Assert.Equal(106u, converted.MaxBindingsPerBindGroup);
        Assert.Equal(107u, converted.MaxSampledTexturesPerShaderStage);
        Assert.Equal(108u, converted.MaxSamplersPerShaderStage);
        Assert.Equal(109u, converted.MaxStorageBuffersPerShaderStage);
        Assert.Equal(110u, converted.MaxStorageTexturesPerShaderStage);
        Assert.Equal(111u, converted.MaxUniformBuffersPerShaderStage);
        Assert.Equal(112ul, converted.MaxUniformBufferBindingSize);
        Assert.Equal(113ul, converted.MaxStorageBufferBindingSize);
        Assert.Equal(114u, converted.MinUniformBufferOffsetAlignment);
        Assert.Equal(115u, converted.MinStorageBufferOffsetAlignment);
        Assert.Equal(116ul, converted.MaxBufferSize);
        Assert.Equal(117u, converted.MaxVertexBuffers);
        Assert.Equal(118u, converted.MaxVertexAttributes);
        Assert.Equal(119u, converted.MaxVertexBufferArrayStride);
        Assert.Equal(120u, converted.MaxColorAttachments);
        Assert.Equal(121u, converted.MaxComputeWorkgroupStorageSize);
        Assert.Equal(122u, converted.MaxComputeWorkgroupSizeX);
        Assert.Equal(123u, converted.MaxComputeWorkgroupSizeY);
        Assert.Equal(124u, converted.MaxComputeWorkgroupSizeZ);
        Assert.Equal(125u, converted.MaxComputeInvocationsPerWorkgroup);
        Assert.Equal(126u, converted.MaxComputeWorkgroupsPerDimension);
    }

    [Fact]
    public void AcaciaRendererAsset_DrawnPassTags_NormalizesAndSerializes()
    {
        var renderer = new AcaciaRenderer3DAsset();
        Assert.Empty(renderer.DrawnPassTags);

        renderer.SetDrawnPassTags(
            new[] { new MaterialPassTag("outline"), new MaterialPassTag("outline"), new MaterialPassTag("cel_rim") }
        );

        Assert.Equal(2, renderer.DrawnPassTags.Count);
        Assert.Equal("outline", renderer.DrawnPassTags[0].Name);
        Assert.Equal("cel_rim", renderer.DrawnPassTags[1].Name);

        var config = TestDataPayload.DecodeTable(renderer.ToPipelineConfigPayload());
        Assert.Equal(new object[] { "outline", "cel_rim" }, TestDataPayload.Array(config, "drawn_pass_tags"));

        Assert.Throws<ArgumentNullException>(() => renderer.SetDrawnPassTags(null!));

        renderer.ClearDrawnPassTags();
        Assert.Empty(renderer.DrawnPassTags);
        var cleared = TestDataPayload.DecodeTable(renderer.ToPipelineConfigPayload());
        Assert.False(cleared.ContainsKey("drawn_pass_tags"));
    }

    [Fact]
    public void CameraRenderOverrides_RejectsInvalidManagedInputsBeforeNativeCall()
    {
        var overrides = new CameraRenderOverrides(TestEntity(15));

        Assert.Throws<ArgumentException>(() => overrides.FeatureEnabled(""));
        Assert.Throws<ArgumentException>(() => overrides.FeatureEnabled("   "));
        Assert.Throws<ArgumentException>(() => overrides.SetFeatureEnabled("", true));
        Assert.Throws<ArgumentException>(() => overrides.ClearFeatureEnabled(" "));
        Assert.Throws<ArgumentException>(() => overrides.FeatureSetting("", "threshold"));
        Assert.Throws<ArgumentException>(() => overrides.FeatureSetting("acacia::bloom", " "));
        Assert.Throws<ArgumentException>(() =>
            overrides.SetFeatureSetting("", "threshold", new SettingValue.F32(1.0f))
        );
        Assert.Throws<ArgumentException>(() =>
            overrides.SetFeatureSetting("acacia::bloom", "", new SettingValue.F32(1.0f))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            overrides.SetFeatureSetting("acacia::bloom", "threshold", new SettingValue.F32(float.NaN))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            overrides.SetFeatureSetting(
                "acacia::bloom",
                "offset",
                new SettingValue.Vec2(new Vector2(float.PositiveInfinity, 0f))
            )
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            overrides.SetFeatureSetting("acacia::bloom", "tint", new SettingValue.Color(new Color(1.5f, 0f, 0f)))
        );
        Assert.Throws<ArgumentException>(() => overrides.ClearFeatureSetting("acacia::bloom", ""));
    }

    [Fact]
    public void AcaciaRendererFeatures_RejectInvalidTypedValues()
    {
        var shadow = new AcaciaShadowFeatureAsset();
        var colorGrading = new AcaciaColorGradingFeatureAsset();
        var antiAliasing = new AcaciaAntiAliasingFeatureAsset();
        var temporal = new AcaciaTemporalAntiAliasingFeatureAsset();

        Assert.Throws<ArgumentOutOfRangeException>(() => shadow.Quality = (ShadowQuality)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => shadow.Filter = (ShadowFilter)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => colorGrading.Mode = (ColorGradingMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => antiAliasing.Mode = (AntiAliasingMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => temporal.Quality = (TemporalAntiAliasingQuality)255);
    }

    [Fact]
    public void Camera3D_RejectsInvalidEnumsBeforeNativeCall()
    {
        var camera = new Camera3D(TestEntity(10));

        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ProjectionType = (ProjectionType)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ClearMode = (CameraClearMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.RenderType = (CameraRenderType)255);
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            camera.Exposure = new ExposureSettings { Mode = (ExposureMode)255 }
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            camera.Exposure = new ExposureSettings { Metering = (ExposureMetering)255 }
        );
    }

    [Fact]
    public void LineRenderer3D_RejectsInvalidValuesBeforeNativeCall()
    {
        var line = new LineRenderer(TestEntity(20));

        Assert.Throws<ArgumentOutOfRangeException>(() => line.PointCount = -1);
        Assert.Throws<ArgumentOutOfRangeException>(() => line.SetPosition(-1, Vector3.Zero));
        Assert.Throws<ArgumentOutOfRangeException>(() => line.SetPosition(0, new Vector3(float.NaN, 0f, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            line.SetPositions(new[] { new Vector3(0f, float.PositiveInfinity, 0f) })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => line.GetPosition(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() => line.StartWidth = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => line.EndWidth = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => line.CornerVertices = -1);
        Assert.Throws<ArgumentOutOfRangeException>(() => line.EndCapVertices = -1);
        Assert.Throws<ArgumentOutOfRangeException>(() => line.Alignment = (LineAlignment)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => line.TextureMode = (TextureMode)255);
    }

    [Fact]
    public void TrailRenderer3D_RejectsInvalidValuesBeforeNativeCall()
    {
        var trail = new TrailRenderer(TestEntity(30));

        Assert.Throws<ArgumentOutOfRangeException>(() => trail.Time = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => trail.MinVertexDistance = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => trail.StartWidth = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => trail.EndWidth = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => trail.CornerVertices = -1);
        Assert.Throws<ArgumentOutOfRangeException>(() => trail.EndCapVertices = -1);
        Assert.Throws<ArgumentOutOfRangeException>(() => trail.Alignment = (LineAlignment)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => trail.TextureMode = (TextureMode)255);
    }

    [Fact]
    public void BillboardRenderer_RejectsInvalidSizeBeforeNativeCall()
    {
        var billboard = new BillboardRenderer(TestEntity(40));

        Assert.Throws<ArgumentOutOfRangeException>(() => billboard.Size = new Vector2(-1.0f, 1.0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => billboard.Size = new Vector2(1.0f, float.NaN));
    }

    [Fact]
    public void Decal_RejectsUnknownChannelFlagsBeforeNativeCall()
    {
        var decal = new Decal(TestEntity(50));

        Assert.Throws<ArgumentException>(() => decal.Material = AssetRef<MaterialAsset>.Empty);
        Assert.Throws<ArgumentOutOfRangeException>(() => decal.Channels = (DecalChannels)8);
    }

    [Fact]
    public void UICanvas_RejectsInvalidValuesBeforeNativeCall()
    {
        var referenceResolution = new Vector2(960.0f, 540.0f);

        Assert.Throws<ArgumentException>(() =>
            UICanvas.Add(
                default,
                Guid.Empty,
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ConstantPixelSize,
                referenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f
            )
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            UICanvas.Add(
                default,
                Guid.NewGuid(),
                (RenderMode)255,
                CanvasScaleMode.ConstantPixelSize,
                referenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f
            )
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                (CanvasScaleMode)255,
                referenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f
            )
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ConstantPixelSize,
                referenceResolution,
                (CanvasScreenMatchMode)255,
                0.5f
            )
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ConstantPixelSize,
                Vector2.Zero,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f
            )
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ConstantPixelSize,
                referenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                2.0f
            )
        );
        Assert.Throws<InvalidOperationException>(() =>
            UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceCamera,
                CanvasScaleMode.ConstantPixelSize,
                referenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f
            )
        );
        Assert.Throws<InvalidOperationException>(() =>
            UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.WorldSpace,
                CanvasScaleMode.ConstantPixelSize,
                referenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f
            )
        );
        Assert.Throws<InvalidEntityException>(() =>
            UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ConstantPixelSize,
                referenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f
            )
        );
        Assert.Throws<InvalidEntityException>(() => UICanvas.Remove(default));

        var canvas = new UICanvas(default);
        Assert.Throws<ArgumentException>(() => canvas.DocumentId = Guid.Empty);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.Mode = (RenderMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.FrameMode = (CanvasFrameMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.ScaleMode = (CanvasScaleMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.ScreenMatchMode = (CanvasScreenMatchMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.ReferenceResolution = Vector2.Zero);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.MatchWidthOrHeight = -1.0f);
        Assert.Throws<InvalidEntityException>(() => canvas.TargetCamera = default(CameraRef));
        Assert.Throws<InvalidEntityException>(() => canvas.WorldPlacement = default(UIWorldPlacement));
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.PixelsPerUnit = 0.0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.WorldSize = default);
    }

    [Fact]
    public void WindowAndCursor_RejectInvalidEnumsBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => Window.Window.Main.Mode = (WindowMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => Window.Window.Main.PresentMode = (PresentMode)4);
        Assert.Throws<ArgumentOutOfRangeException>(() => Window.Window.Main.CursorLockMode = (CursorLockMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => Window.Window.Main.Theme = (WindowTheme)3);
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Cursor.SetCursor(TextureRef.Empty, Vector2.Zero, (CursorMode)255)
        );
    }

    [Fact]
    public void SpriteRenderer_RejectsEmptySpriteBeforeNativeCall()
    {
        var renderer = new SpriteRenderer(TestEntity(80));

        Assert.Throws<ArgumentException>(() => renderer.Sprite = AssetRef<SpriteAsset>.Empty);
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.DrawMode = (SpriteDrawMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.FilterMode = (SpriteFilterMode)255);
    }

    [Fact]
    public void SkinnedMeshRenderer3D_RejectsInvalidSkinAndBlendShapeInputsBeforeNativeCall()
    {
        var renderer = new SkinnedMeshRenderer(TestEntity(90));

        Assert.Same(renderer.BlendShapes, renderer.BlendShapes);
        Assert.Throws<ArgumentNullException>(() => renderer.BlendShapes.Find(null!));
        Assert.Throws<ArgumentNullException>(() => renderer.BlendShapes.SetWeight(null!, 0f));
        Assert.Throws<ArgumentNullException>(() => renderer.BlendShapes.Weight(null!));

        var invalidMatrix = Matrix4x4.Identity;
        invalidMatrix.M33 = float.NaN;
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.SetSkinMatrices(new[] { invalidMatrix }));

        Assert.Throws<ArgumentNullException>(() => renderer.SetSkinInfluences(null!));
        Assert.Throws<ArgumentNullException>(() => renderer.SetSkinning(ReadOnlySpan<Matrix4x4>.Empty, null!));
    }

    [Fact]
    public void SkinInfluences_SortsEachVertexStrongestFirstAndNormalizesIt()
    {
        var influences = new SkinInfluences(
            new byte[] { 3, 0, 1 },
            new[]
            {
                new SkinInfluence(4, 1.0f),
                new SkinInfluence(7, 2.0f),
                new SkinInfluence(9, 1.0f),
                new SkinInfluence(2, 0.5f),
            }
        );

        Assert.Equal(3, influences.VertexCount);
        Assert.Equal(3, influences.MaxPerVertex);
        Assert.Equal(
            new[] { new SkinInfluence(7, 0.5f), new SkinInfluence(4, 0.25f), new SkinInfluence(9, 0.25f) },
            influences.Vertex(0).ToArray()
        );
        Assert.True(influences.Vertex(1).IsEmpty);
        Assert.Equal(new[] { new SkinInfluence(2, 1.0f) }, influences.Vertex(2).ToArray());
        Assert.Throws<ArgumentOutOfRangeException>(() => influences.Vertex(3));
        Assert.Throws<ArgumentOutOfRangeException>(() => influences.Vertex(-1));
    }

    [Fact]
    public void SkinInfluences_TakesMoreThanFourInfluencesAndKeepsWeightlessVertices()
    {
        var list = new SkinInfluence[8];
        for (int joint = 0; joint < 6; joint++)
            list[joint] = new SkinInfluence((ushort)joint, joint + 1);
        list[6] = new SkinInfluence(3, 0.0f);
        list[7] = new SkinInfluence(1, 0.0f);
        var influences = new SkinInfluences(new byte[] { 6, 2 }, list);

        Assert.Equal(6, influences.MaxPerVertex);
        ReadOnlySpan<SkinInfluence> first = influences.Vertex(0);
        Assert.Equal(6, first.Length);
        for (int slot = 0; slot < first.Length; slot++)
            Assert.Equal(new SkinInfluence((ushort)(5 - slot), (6 - slot) / 21.0f), first[slot]);
        Assert.Equal(new[] { new SkinInfluence(3, 0.0f), new SkinInfluence(1, 0.0f) }, influences.Vertex(1).ToArray());
        Assert.Equal(0, new SkinInfluences(ReadOnlySpan<byte>.Empty, ReadOnlySpan<SkinInfluence>.Empty).MaxPerVertex);
    }

    [Fact]
    public void SkinInfluences_RejectsCountsAndWeightsRustRefuses()
    {
        Assert.Throws<ArgumentException>(() => new SkinInfluences(new byte[] { 2 }, new[] { new SkinInfluence(0, 1) }));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new SkinInfluences(new byte[] { 1 }, new[] { new SkinInfluence(0, float.NaN) })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new SkinInfluences(new byte[] { 1 }, new[] { new SkinInfluence(0, float.PositiveInfinity) })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new SkinInfluences(new byte[] { 2 }, new[] { new SkinInfluence(0, 1), new SkinInfluence(1, -0.5f) })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new SkinInfluences(
                new byte[] { 2 },
                new[] { new SkinInfluence(0, float.MaxValue), new SkinInfluence(1, float.MaxValue) }
            )
        );
    }

    [Fact]
    public void CameraLens_FocalLengthAndFovRoundTripAndValidate()
    {
        var lens = CameraLens.Default;
        float focalLength = lens.FocalLengthForFov(lens.FieldOfView);
        Assert.InRange(focalLength, 20.78f, 20.79f);
        float fov = lens.FovForFocalLength(focalLength);
        Assert.InRange(MathF.Abs(fov - lens.FieldOfView), 0f, 1e-5f);

        Assert.Throws<ArgumentOutOfRangeException>(() => lens.FocalLengthForFov(0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => lens.FocalLengthForFov(MathF.PI));
        Assert.Throws<ArgumentOutOfRangeException>(() => lens.FocalLengthForFov(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => lens.FovForFocalLength(0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => lens.FovForFocalLength(-50f));
        Assert.Throws<ArgumentOutOfRangeException>(() => lens.FovForFocalLength(float.PositiveInfinity));
    }

    private static Entity TestEntity(ulong bits) => new Entity(bits);
}
