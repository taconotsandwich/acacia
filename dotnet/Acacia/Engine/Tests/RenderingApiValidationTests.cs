using System.Numerics;
using Acacia.Engine.Cloth;
using Acacia.Engine.Compute;
using Acacia.Engine.Lighting2D;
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
    public void StylizedMaterial_ExposesTypedEffectMaskTextures()
    {
        Type textureReference = typeof(AssetRef<TextureAsset>);
        Assert.Equal(
            textureReference,
            typeof(StylizedMaterial).GetProperty(nameof(StylizedMaterial.RimMaskTextureAsset))!.PropertyType
        );
        Assert.Equal(
            textureReference,
            typeof(StylizedMaterial).GetProperty(nameof(StylizedMaterial.OutlineMaskTextureAsset))!.PropertyType
        );
    }

    [Fact]
    public void RenderTexture_RejectsInvalidFormatBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new RenderTextureDescriptor(16, 16, (TextureFormat)255));
        Assert.Throws<ArgumentOutOfRangeException>(() => new RenderTexture(16, 16, (TextureFormat)255));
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
            Assert.Throws<ArgumentOutOfRangeException>(() => new RenderTexture(16, 16, format));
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
    public void Material_RejectsInvalidAlphaModeBeforeNativeCall()
    {
        var material = new UnlitMaterial(1, 1);

        Assert.Throws<ArgumentOutOfRangeException>(() => material.AlphaMode = (AlphaMode)255);
    }

    [Fact]
    public void Material_ToAssetRef_WrapsTheMaterialIdAndIsAssignableToRendererSlots()
    {
        // A runtime-created material's id lives in the MaterialStore, not the asset
        // registry, but ToAssetRef still yields a non-empty reference assignable to a
        // renderer's AssetRef<MaterialAsset> material slot.
        var material = new UnlitMaterial(1, 1);

        AssetRef<MaterialAsset> reference = material.ToAssetRef();
        Assert.False(reference.IsEmpty);
        Assert.Equal(Material.LoHiToGuid(material.IdLo, material.IdHi), reference.Id.Value);

        // The renderer material slot is the same AssetRef<MaterialAsset> type, so the
        // runtime material's reference type-checks into it.
        AssetRef<MaterialAsset> slot = reference;
        Assert.Equal(reference, slot);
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
    public void MeshRenderer3D_RejectsEmptyMaterialBeforeNativeCall()
    {
        var renderer = new MeshRenderer(TestEntity(91));

        Assert.Throws<ArgumentException>(() => renderer.Material = AssetRef<MaterialAsset>.Empty);
    }

    [Fact]
    public void BillboardRenderer_RejectsEmptyMaterialBeforeNativeCall()
    {
        var renderer = new BillboardRenderer(TestEntity(92));

        Assert.Throws<ArgumentException>(() => renderer.Material = AssetRef<MaterialAsset>.Empty);
    }

    [Fact]
    public void SkinnedMeshRenderer3D_RejectsEmptyMaterialBeforeNativeCall()
    {
        var renderer = new SkinnedMeshRenderer(TestEntity(93));

        Assert.Throws<ArgumentException>(() => renderer.Material = AssetRef<MaterialAsset>.Empty);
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
        Assert.Throws<ArgumentNullException>(() => shader.SetTexture("texture", null!));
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

        Assert.Throws<ArgumentNullException>(() => AsyncGpuReadback.Request((RenderTexture)null!));
        var rt = RenderTexture.WrapBorrowed(456);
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
        Assert.Throws<ArgumentNullException>(() => cloth.SetCoefficients(null!));
        Assert.Throws<ArgumentOutOfRangeException>(() => new ClothSkinningCoefficient(-0.01f, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            cloth.SetCoefficients(
                new[]
                {
                    new ClothSkinningCoefficient { MaxDistance = 0f, CollisionSphereDistance = float.NaN },
                }
            )
        );
        var collider = TestEntity(125);
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            cloth.AddCapsuleCollider(collider, Vector3.Zero, new Vector3(float.PositiveInfinity, 0f, 0f), 1f)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => cloth.AddSphereCollider(collider, Vector3.Zero, 0f));
        Assert.Throws<ArgumentNullException>(() => cloth.AddCapsuleCollider(null!, Vector3.Zero, Vector3.UnitY, 1f));
        Assert.Throws<ArgumentNullException>(() => cloth.AddSphereCollider(null!, Vector3.Zero, 1f));

        Assert.Equal(1.0f, cloth.StretchStiffness);
        Assert.Equal(10u, cloth.SolverFrequency);
    }

    [Fact]
    public void PrimitiveMesh_RejectsInvalidKindAndSubdivisionsBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => PrimitiveMesh.Create((PrimitiveKind)255, 0, 0));
        Assert.Throws<ArgumentOutOfRangeException>(() => PrimitiveMesh.Create(PrimitiveKind.Sphere, 2, 8));
        Assert.Throws<ArgumentOutOfRangeException>(() => PrimitiveMesh.Create(PrimitiveKind.Sphere, 3, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => PrimitiveMesh.Create(PrimitiveKind.Capsule, 2, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => PrimitiveMesh.Create(PrimitiveKind.Capsule, 3, 0));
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
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ExposureMode = (ExposureMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ExposureMetering = (ExposureMetering)255);
    }

    [Fact]
    public void Light3D_RejectsInvalidValuesBeforeNativeCall()
    {
        var directional = new DirectionalLight3D(TestEntity(11));
        var point = new PointLight3D(TestEntity(12));
        var spot = new SpotLight(TestEntity(13));

        Assert.Throws<ArgumentOutOfRangeException>(() => directional.Color = new Color(-0.01f, 1f, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => directional.Intensity = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => point.Range = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => directional.AngularDiameter = 181f);
        Assert.Throws<ArgumentOutOfRangeException>(() => directional.ShadowResolution = 0);
        Assert.Throws<ArgumentOutOfRangeException>(() => point.SourceRadius = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => spot.SourceRadius = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => spot.Color = new Color(1f, 1f, 1.01f));
        Assert.Throws<ArgumentOutOfRangeException>(() => spot.InnerAngle = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => spot.OuterAngle = -0.01f);
    }

    [Fact]
    public void Light2D_RejectsInvalidValuesBeforeNativeCall()
    {
        var ambient = new AmbientLight(TestEntity(14));
        var directional = new DirectionalLight2D(TestEntity(15));
        var point = new PointLight2D(TestEntity(16));

        Assert.Throws<ArgumentOutOfRangeException>(() => ambient.ColorG = 2.0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => ambient.Intensity = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => directional.DirectionX = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => point.Radius = -1.0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => point.Falloff = 0.0f);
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
        Assert.Throws<ArgumentOutOfRangeException>(() => Window.Window.Main.CursorLockMode = (CursorLockMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => Cursor.SetCursor(null, Vector2.Zero, (CursorMode)255));
    }

    [Fact]
    public void SpriteRenderer_RejectsEmptySpriteBeforeNativeCall()
    {
        var renderer = new SpriteRenderer(TestEntity(80));

        Assert.Throws<ArgumentException>(() => renderer.Sprite = AssetRef<SpriteAsset>.Empty);
    }

    [Fact]
    public void SkinnedMeshRenderer3D_RejectsInvalidSkinAndBlendShapeInputsBeforeNativeCall()
    {
        var renderer = new SkinnedMeshRenderer(TestEntity(90));

        Assert.Throws<ArgumentException>(() => renderer.FindBlendShape(" "));
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.GetBlendShapeName(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.SetBlendShapeWeight("smile", -0.01f));
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.SetBlendShapeWeight(-1, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.GetBlendShapeWeight(-1));

        var invalidMatrix = Matrix4x4.Identity;
        invalidMatrix.M33 = float.NaN;
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.SetSkinMatrices(new[] { invalidMatrix }));

        var invalidInfluence = new SkinInfluence(0, 1, 2, 3, 1.0f, 0.0f, 0.0f, 1.1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.SetSkinInfluences(new[] { invalidInfluence }));
    }

    private static Entity TestEntity(ulong bits) => new Entity(bits);
}
