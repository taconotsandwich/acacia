using System.Numerics;
using Color = Acacia.Engine.Mathematics.Color;

using Acacia.Engine.Cameras;
using Acacia.Engine.Cameras3D;
using Acacia.Engine.Lighting2D;
using Acacia.Engine.Lighting3D;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.UI;

using Xunit;

namespace Acacia.Engine.Tests;

public class RenderingApiValidationTests
{
    [Fact]
    public void StylizedMaterial_ExposesTypedEffectMaskTextures()
    {
        Type textureReference = typeof(AssetRef<TextureAsset>);
        Assert.Equal(
            textureReference,
            typeof(StylizedMaterial).GetProperty(nameof(StylizedMaterial.RimMaskTextureAsset))!.PropertyType);
        Assert.Equal(
            textureReference,
            typeof(StylizedMaterial).GetProperty(nameof(StylizedMaterial.OutlineMaskTextureAsset))!.PropertyType);
    }

    [Fact]
    public void RenderTexture_RejectsInvalidFormatBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(
            () => new RenderTextureDescriptor(16, 16, (RenderTexture.Format)255));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => new RenderTexture(16, 16, (RenderTexture.Format)255));
    }

    [Fact]
    public void Texture_RejectsInvalidEnumsBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(
            () => new Texture(16, 16, (Texture.TextureFormat)255));

        var texture = Texture.WrapBorrowed(1);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => texture.SetFilterMode((Texture.FilterMode)255));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => texture.SetWrapMode((Texture.TextureWrapMode)255));
    }

    [Fact]
    public void Material_RejectsInvalidAlphaModeBeforeNativeCall()
    {
        var material = new UnlitMaterial(1, 1);

        Assert.Throws<ArgumentOutOfRangeException>(
            () => material.AlphaMode = (AlphaMode)255);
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
        var renderer = new MeshRenderer3D(TestEntity(91));

        Assert.Throws<ArgumentException>(
            () => renderer.Material = AssetRef<MaterialAsset>.Empty);
    }

    [Fact]
    public void BillboardRenderer_RejectsEmptyMaterialBeforeNativeCall()
    {
        var renderer = new BillboardRenderer(TestEntity(92));

        Assert.Throws<ArgumentException>(
            () => renderer.Material = AssetRef<MaterialAsset>.Empty);
    }

    [Fact]
    public void SkinnedMeshRenderer3D_RejectsEmptyMaterialBeforeNativeCall()
    {
        var renderer = new SkinnedMeshRenderer3D(TestEntity(93));

        Assert.Throws<ArgumentException>(
            () => renderer.Material = AssetRef<MaterialAsset>.Empty);
    }

    [Fact]
    public void ComputeBuffer_RejectsInvalidTypeBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(
            () => new ComputeBuffer(1, 16, (ComputeBufferType)255));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => new ComputeBuffer(int.MaxValue, 2));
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
        Assert.Equal(ComputeBufferType.Default, buffer.Type);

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
        Assert.Throws<ArgumentOutOfRangeException>(() => shader.SetVector("value", new Vector4(0f, 1f, float.PositiveInfinity, 1f)));
        Assert.Throws<ArgumentNullException>(() => shader.SetBuffer("buffer", null!));
        Assert.Throws<ArgumentNullException>(() => shader.SetTexture("texture", null!));
        Assert.Throws<ArgumentOutOfRangeException>(() => shader.Dispatch(-1, 1, 1, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => shader.Dispatch(0, 0, 1, 1));
    }

    [Fact]
    public void AsyncGpuReadback_RejectsMismatchedReadbackShapeBeforeNativeCall()
    {
        var request = new GpuReadbackRequest(123, byteLength: 8);

        Assert.Throws<ArgumentOutOfRangeException>(() => request.GetData<int>(-1));
        Assert.Throws<ArgumentException>(() => request.GetData<int>(1));
        Assert.Throws<ArgumentException>(() => request.GetData<int>(new int[1]));
        Assert.Throws<ArgumentException>(() => request.GetData<byte>(new byte[7]));
    }

    [Fact]
    public void Cloth_RejectsInvalidManagedInputsBeforeNativeCall()
    {
        var cloth = new Cloth(TestEntity(124));

        Assert.Throws<ArgumentOutOfRangeException>(() => cloth.StretchStiffness = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => cloth.BendStiffness = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => cloth.Damping = 1.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => cloth.Friction = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => cloth.SelfCollisionDistance = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => cloth.WorldCollisionDistance = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => cloth.SolverFrequency = 0);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => cloth.ExternalAcceleration = new Vector3(0f, float.NaN, 0f));
        Assert.Throws<ArgumentNullException>(() => cloth.SetCoefficients(null!));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => new ClothSkinningCoefficient(-0.01f, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => cloth.SetCoefficients(new[] { new ClothSkinningCoefficient { MaxDistance = 0f, CollisionSphereDistance = float.NaN } }));
        var collider = TestEntity(125);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => cloth.AddCapsuleCollider(collider, Vector3.Zero, new Vector3(float.PositiveInfinity, 0f, 0f), 1f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => cloth.AddSphereCollider(collider, Vector3.Zero, 0f));
        Assert.Throws<ArgumentNullException>(
            () => cloth.AddCapsuleCollider(null!, Vector3.Zero, Vector3.UnitY, 1f));
        Assert.Throws<ArgumentNullException>(
            () => cloth.AddSphereCollider(null!, Vector3.Zero, 1f));

        Assert.Equal(1.0f, cloth.StretchStiffness);
        Assert.Equal(10u, cloth.SolverFrequency);
    }

    [Fact]
    public void PrimitiveMesh_RejectsInvalidKindAndSubdivisionsBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(
            () => PrimitiveMesh.Create((PrimitiveKind)255, 0, 0));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => PrimitiveMesh.Create(PrimitiveKind.Sphere, 2, 8));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => PrimitiveMesh.Create(PrimitiveKind.Sphere, 3, 1));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => PrimitiveMesh.Create(PrimitiveKind.Capsule, 2, 1));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => PrimitiveMesh.Create(PrimitiveKind.Capsule, 3, 0));
    }

    [Fact]
    public void AcaciaRendererAsset_RejectsInvalidTypedValues()
    {
        var renderer = new AcaciaRendererAsset3D();
        var pipeline = new AcaciaRenderPipelineAsset();

        Assert.Throws<ArgumentOutOfRangeException>(
            () => renderer.RenderingPath = (AcaciaRendererPath)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => pipeline.HdrFormat = (AcaciaHdrRenderTargetFormat)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => pipeline.LdrFormat = (AcaciaLdrRenderTargetFormat)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => pipeline.DepthFormat = (AcaciaDepthRenderTargetFormat)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => pipeline.SampleCount = 3);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => pipeline.MsaaSampleCount = (AcaciaMsaaSampleCount)16);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => pipeline.DefaultCamera3DExposureMode = (ExposureMode)255);

        (Type Type, string Namespace)[] movedTypes =
        {
            (typeof(AcaciaBloomFeature), "Acacia.Engine.Rendering"),
            (typeof(AcaciaRendererAsset), "Acacia.Engine.Rendering"),
            (typeof(AcaciaUiOverlayFeature), "Acacia.Engine.Rendering"),
            (typeof(AcaciaRendererFeatureAsset), "Acacia.Engine.Rendering"),
            (typeof(AcaciaRendererFeatureAsset2D), "Acacia.Engine.Rendering"),
            (typeof(AcaciaRendererFeatureAsset3D), "Acacia.Engine.Rendering"),
            (typeof(AcaciaRenderPipelineAsset), "Acacia.Engine.Rendering"),
            (typeof(Graphics), "Acacia.Engine.Rendering"),
            (typeof(GraphicsCapabilitiesInfo), "Acacia.Engine.Rendering"),
            (typeof(GraphicsRuntimeInfo), "Acacia.Engine.Rendering"),
            (typeof(GraphicsRuntimeInfoJson), "Acacia.Engine.Rendering"),
            (typeof(RenderTexture), "Acacia.Engine.Rendering"),
            (typeof(Renderer), "Acacia.Engine.Rendering"),
            (typeof(Renderer2D), "Acacia.Engine.Rendering"),
            (typeof(Renderer3D), "Acacia.Engine.Rendering"),
            (typeof(Texture), "Acacia.Engine.Rendering"),
            (typeof(AsyncGPUReadback), "Acacia.Engine.Rendering"),
            (typeof(ComputeBuffer), "Acacia.Engine.Rendering"),
            (typeof(ComputeShader), "Acacia.Engine.Rendering"),
            (typeof(Sprite), "Acacia.Engine.Rendering"),
            (typeof(TextureAtlas), "Acacia.Engine.Rendering"),
            (typeof(MeshAsset), "Acacia.Engine.Rendering"),
            (typeof(LitMaterial), "Acacia.Engine.Rendering"),
            (typeof(Material), "Acacia.Engine.Rendering"),
            (typeof(Mesh), "Acacia.Engine.Rendering"),
            (typeof(PbrMaterial), "Acacia.Engine.Rendering"),
            (typeof(PrimitiveMesh), "Acacia.Engine.Rendering"),
            (typeof(StylizedMaterial), "Acacia.Engine.Rendering"),
            (typeof(UnlitMaterial), "Acacia.Engine.Rendering"),
            (typeof(AcaciaRendererAsset2D), "Acacia.Engine.Rendering2D"),
            (typeof(AcaciaSpritesFeature), "Acacia.Engine.Rendering2D"),
            (typeof(SpriteRenderer), "Acacia.Engine.Rendering2D"),
            (typeof(AcaciaShadowFeature), "Acacia.Engine.Rendering3D"),
            (typeof(AcaciaTemporalAntiAliasingFeature), "Acacia.Engine.Rendering3D"),
            (typeof(AcaciaTemporalAntiAliasingQuality), "Acacia.Engine.Rendering3D"),
            (typeof(AcaciaRendererPath), "Acacia.Engine.Rendering3D"),
            (typeof(AcaciaRendererAsset3D), "Acacia.Engine.Rendering3D"),
            (typeof(BillboardRenderer), "Acacia.Engine.Rendering3D"),
            (typeof(DecalChannels), "Acacia.Engine.Rendering3D"),
            (typeof(Decal), "Acacia.Engine.Rendering3D"),
            (typeof(LineRenderer3D), "Acacia.Engine.Rendering3D"),
            (typeof(LineAlignment), "Acacia.Engine.Rendering3D"),
            (typeof(TextureMode), "Acacia.Engine.Rendering3D"),
            (typeof(MeshFilter3D), "Acacia.Engine.Rendering3D"),
            (typeof(MeshRenderer3D), "Acacia.Engine.Rendering3D"),
            (typeof(SkinnedMeshRenderer3D), "Acacia.Engine.Rendering3D"),
            (typeof(TrailRenderer3D), "Acacia.Engine.Rendering3D"),
        };
        var engineAssembly = typeof(AcaciaScript).Assembly;

        foreach ((Type type, string expectedNamespace) in movedTypes)
        {
            Assert.Equal(expectedNamespace, type.Namespace);
            Assert.Null(engineAssembly.GetType($"Acacia.Engine.{type.Name}", throwOnError: false));
        }

        Assert.Equal("Acacia.Engine", typeof(SkinInfluence).Namespace);
        Assert.Null(engineAssembly.GetType("Acacia.Engine.Rendering3D.SkinInfluence", throwOnError: false));
    }

    [Fact]
    public void AcaciaRendererFeatures_RejectInvalidTypedValues()
    {
        var shadow = new AcaciaShadowFeature();
        var colorGrading = new AcaciaColorGradingFeature();
        var antiAliasing = new AcaciaAntiAliasingFeature();
        var temporal = new AcaciaTemporalAntiAliasingFeature();

        Assert.Throws<ArgumentOutOfRangeException>(
            () => shadow.Quality = (AcaciaShadowQuality)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => shadow.Filter = (ShadowFilter)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => colorGrading.Mode = (AcaciaColorGradingMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => antiAliasing.Mode = (AcaciaAntiAliasingMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => temporal.Quality = (AcaciaTemporalAntiAliasingQuality)255);
    }

    [Fact]
    public void Camera3D_RejectsInvalidEnumsBeforeNativeCall()
    {
        var camera = new Camera3D(TestEntity(10));

        Assert.Throws<ArgumentOutOfRangeException>(
            () => camera.ProjectionType = (ProjectionType)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => camera.ClearMode = (CameraClearMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => camera.RenderType = (CameraRenderType)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => camera.ExposureMode = (ExposureMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => camera.ExposureMetering = (ExposureMetering)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => camera.Effects = (CameraEffects)4);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => camera.Effects = CameraEffects.DepthOfField | (CameraEffects)128);
    }

    [Fact]
    public void Light3D_RejectsInvalidValuesBeforeNativeCall()
    {
        var directional = new DirectionalLight3D(TestEntity(11));
        var point = new PointLight3D(TestEntity(12));
        var spot = new SpotLight3D(TestEntity(13));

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
        var ambient = new AmbientLight2D(TestEntity(14));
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
        var line = new LineRenderer3D(TestEntity(20));

        Assert.Throws<ArgumentOutOfRangeException>(() => line.PointCount = -1);
        Assert.Throws<ArgumentOutOfRangeException>(() => line.SetPosition(-1, Vector3.Zero));
        Assert.Throws<ArgumentOutOfRangeException>(() => line.SetPosition(0, new Vector3(float.NaN, 0f, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => line.SetPositions(new[] { new Vector3(0f, float.PositiveInfinity, 0f) }));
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
        var trail = new TrailRenderer3D(TestEntity(30));

        Assert.Throws<ArgumentOutOfRangeException>(() => trail.Time = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => trail.MinVertexDistance = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => trail.StartWidth = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => trail.EndWidth = float.PositiveInfinity);
    }

    [Fact]
    public void BillboardRenderer_RejectsInvalidSizeBeforeNativeCall()
    {
        var billboard = new BillboardRenderer(TestEntity(40));

        Assert.Throws<ArgumentOutOfRangeException>(
            () => billboard.Size = new Vector2(-1.0f, 1.0f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => billboard.Size = new Vector2(1.0f, float.NaN));
    }

    [Fact]
    public void Decal_RejectsUnknownChannelFlagsBeforeNativeCall()
    {
        var decal = new Decal(TestEntity(50));

        Assert.Throws<ArgumentException>(
            () => decal.Material = AssetRef<MaterialAsset>.Empty);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => decal.Channels = (DecalChannels)8);
    }

    [Fact]
    public void UICanvas_RejectsInvalidValuesBeforeNativeCall()
    {
        var referenceResolution = new Vector2(960.0f, 540.0f);

        Assert.Throws<ArgumentException>(
            () => UICanvas.Add(
                default,
                Guid.Empty,
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ConstantPixelSize,
                referenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => UICanvas.Add(
                default,
                Guid.NewGuid(),
                (RenderMode)255,
                CanvasScaleMode.ConstantPixelSize,
                referenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                (CanvasScaleMode)255,
                referenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ConstantPixelSize,
                referenceResolution,
                (CanvasScreenMatchMode)255,
                0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ConstantPixelSize,
                Vector2.Zero,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ConstantPixelSize,
                referenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                2.0f));
        Assert.Throws<InvalidOperationException>(
            () => UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceCamera,
                CanvasScaleMode.ConstantPixelSize,
                referenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f));
        Assert.Throws<InvalidOperationException>(
            () => UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.WorldSpace,
                CanvasScaleMode.ConstantPixelSize,
                referenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f));
        Assert.Throws<InvalidEntityException>(
            () => UICanvas.Add(
                default,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ConstantPixelSize,
                referenceResolution,
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f));
        Assert.Throws<InvalidEntityException>(() => UICanvas.Remove(default));

        var canvas = new UICanvas(default);
        Assert.Throws<ArgumentException>(() => canvas.DocumentId = Guid.Empty);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.Mode = (RenderMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.ScaleMode = (CanvasScaleMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => canvas.ScreenMatchMode = (CanvasScreenMatchMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.ReferenceResolution = Vector2.Zero);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.MatchWidthOrHeight = -1.0f);
        Assert.Throws<InvalidEntityException>(() => canvas.TargetCamera = default(CameraRef));
        Assert.Throws<InvalidEntityException>(
            () => canvas.WorldPlacement = default(UIWorldPlacement));
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.PixelsPerUnit = 0.0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.WorldSize = default);
    }

    [Fact]
    public void WindowAndCursor_RejectInvalidEnumsBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(
            () => Window.Main.Mode = (WindowMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => Window.Main.CursorLockMode = (CursorLockMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => Cursor.SetCursor(null, Vector2.Zero, (CursorMode)255));
    }

    [Fact]
    public void SpriteRenderer_RejectsEmptySpriteBeforeNativeCall()
    {
        var renderer = new SpriteRenderer(TestEntity(80));

        Assert.Throws<ArgumentException>(
            () => renderer.Sprite = AssetRef<Sprite>.Empty);
    }

    [Fact]
    public void SkinnedMeshRenderer3D_RejectsInvalidSkinAndBlendShapeInputsBeforeNativeCall()
    {
        var renderer = new SkinnedMeshRenderer3D(TestEntity(90));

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

    private static EntityRef TestEntity(ulong bits) =>
        new(new Entity { Bits = bits });
}
