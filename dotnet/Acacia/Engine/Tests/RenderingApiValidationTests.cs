using System.Numerics;

using Acacia.Engine.Lighting2D;

using Xunit;

namespace Acacia.Engine.Tests;

public class RenderingApiValidationTests
{
    [Fact]
    public void RenderTexture_RejectsInvalidFormatBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(
            () => new RenderTextureDescriptor(16, 16, (RenderTexture.Format)255));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => new RenderTexture(16, 16, (RenderTexture.Format)255));
    }

    [Fact]
    public void Texture2D_RejectsInvalidEnumsBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(
            () => new Texture2D(16, 16, (Texture2D.TextureFormat)255));

        var texture = Texture2D.WrapBorrowed(1);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => texture.SetFilterMode((Texture2D.FilterMode)255));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => texture.SetWrapMode((Texture2D.TextureWrapMode)255));
    }

    [Fact]
    public void Material_RejectsInvalidAlphaModeBeforeNativeCall()
    {
        var material = new UnlitMaterial(1, 1);

        Assert.Throws<ArgumentOutOfRangeException>(
            () => material.AlphaMode = (AlphaMode)255);
    }

    [Fact]
    public void ComputeBuffer_RejectsInvalidTypeBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(
            () => new ComputeBuffer(1, 16, (ComputeBufferType)255));
        GC.Collect();
        GC.WaitForPendingFinalizers();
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
        var renderer = new AcaciaRendererAsset();

        Assert.Throws<ArgumentOutOfRangeException>(
            () => renderer.RenderingPath = (AcaciaRenderingPath)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => renderer.HdrFormat = (AcaciaHdrRenderTargetFormat)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => renderer.LdrFormat = (AcaciaLdrRenderTargetFormat)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => renderer.DepthFormat = (AcaciaDepthRenderTargetFormat)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => renderer.SampleCount = 3);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => renderer.MsaaSampleCount = (AcaciaMsaaSampleCount)16);
    }

    [Fact]
    public void AcaciaRendererFeatures_RejectInvalidTypedValues()
    {
        var shadow = new AcaciaShadowFeature();
        var colorGrading = new AcaciaColorGradingFeature();
        var antiAliasing = new AcaciaAntiAliasingFeature();

        Assert.Throws<ArgumentOutOfRangeException>(
            () => shadow.Quality = (AcaciaShadowQuality)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => colorGrading.Mode = (AcaciaColorGradingMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => antiAliasing.Mode = (AcaciaAntiAliasingMode)255);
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
    }

    [Fact]
    public void Light3D_RejectsInvalidValuesBeforeNativeCall()
    {
        var directional = new DirectionalLight3D(TestEntity(11));
        var point = new PointLight3D(TestEntity(12));
        var spot = new SpotLight3D(TestEntity(13));

        Assert.Throws<ArgumentOutOfRangeException>(() => directional.ColorR = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => directional.Intensity = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => point.Range = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => spot.ColorB = 1.01f);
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
    public void BillboardRenderer3D_RejectsInvalidSizeBeforeNativeCall()
    {
        var billboard = new BillboardRenderer3D(TestEntity(40));

        Assert.Throws<ArgumentOutOfRangeException>(
            () => billboard.Size = new Vector2(-1.0f, 1.0f));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => billboard.Size = new Vector2(1.0f, float.NaN));
    }

    [Fact]
    public void Decal3D_RejectsUnknownChannelFlagsBeforeNativeCall()
    {
        var decal = new Decal3D(TestEntity(50));

        Assert.Throws<ArgumentOutOfRangeException>(
            () => decal.Channels = (DecalChannels)8);
    }

    [Fact]
    public void ParticleSystem3D_RejectsInvalidValuesBeforeNativeCall()
    {
        var particles = new ParticleSystem3D(TestEntity(60));

        Assert.Throws<ArgumentOutOfRangeException>(
            () => particles.Backend = (ParticleBackend)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => particles.MaxParticles = -1);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => particles.Emit(-1));
        particles.Emit(0);
    }

    [Fact]
    public void ParticleSystem2D_RejectsInvalidValuesBeforeNativeCall()
    {
        var particles = new ParticleSystem2D(TestEntity(61));

        Assert.Throws<ArgumentOutOfRangeException>(
            () => particles.Backend = (ParticleBackend)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => particles.MaxParticles = -1);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => particles.Emit(-1));
        particles.Emit(0);
    }

    [Fact]
    public void UICanvas_RejectsInvalidRenderModeBeforeNativeCall()
    {
        var canvas = new UICanvas(TestEntity(70));

        Assert.Throws<ArgumentOutOfRangeException>(
            () => canvas.Mode = (RenderMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(
            () => UICanvas.Add(TestEntity(71), Guid.NewGuid(), (RenderMode)255));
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

    private static EntityRef TestEntity(ulong bits) =>
        new(new Entity { Bits = bits });
}
