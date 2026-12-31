using System.Numerics;
using Acacia.Editor.Testing;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Serialization;
using Acacia.Testing;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection(ScriptPacketDataPlaneCollection.Name)]
public class CameraOutputApiTests
{
    private static Entity FakeEntity(ulong bits) => new Entity(bits);

    [Fact]
    public void CameraViewport_SanitizedClampsToTarget()
    {
        var viewport = new CameraViewport(0.75f, -1.0f, 0.75f, 2.0f).Sanitized();

        Assert.Equal(0.75f, viewport.X);
        Assert.Equal(0.0f, viewport.Y);
        Assert.Equal(0.25f, viewport.Width);
        Assert.Equal(1.0f, viewport.Height);
    }

    [Fact]
    public void CameraViewport_SanitizedRejectsInvalidValues()
    {
        Assert.Equal(CameraViewport.Full, new CameraViewport(float.NaN, 0.0f, 1.0f, 1.0f).Sanitized());
    }

    [Fact]
    public void RenderTextureDescriptor_HdrUsesFloatColorFormat()
    {
        var descriptor = RenderTextureDescriptor.Hdr(1920, 1080);

        Assert.Equal(1920, descriptor.Width);
        Assert.Equal(1080, descriptor.Height);
        Assert.Equal(TextureFormat.Rgba16Float, descriptor.Format);
        Assert.True(descriptor.IsHdr);

        foreach (var format in new[] { TextureFormat.Rgba32Float, TextureFormat.Rg11B10Ufloat })
        {
            var hdr = new RenderTextureDescriptor(1920, 1080, format);
            Assert.Equal(format, hdr.Format);
            Assert.True(hdr.IsHdr);
        }
    }

    [Fact]
    public void RenderTextureDescriptor_RejectsInvalidSize()
    {
        Assert.Throws<ArgumentException>(() => new RenderTextureDescriptor(0, 1080));
        Assert.Throws<ArgumentException>(() => new RenderTextureDescriptor(1920, -1));
    }

    [Fact]
    public void ScreenProjectionsCommitPendingTransformWrites()
    {
        Entity entity = FakeEntity(1);
        var camera2D = new Camera2D(entity);
        var camera3D = new Camera3D(entity);

        PendingTransformWrites.AssertCommittedBy(
            entity,
            () => camera2D.WorldToScreenPoint(Vector2.One),
            () => camera2D.ScreenToWorldPoint(Vector2.One),
            () => camera3D.WorldToScreenPoint(Vector3.One, 16f, 9f),
            () => camera3D.ScreenToWorldPoint(Vector3.One, 16f, 9f),
            () => camera3D.ScreenPointToRay(Vector2.One, 16f, 9f)
        );
    }

    [Fact]
    public void Camera2D_RejectsInvalidValuesBeforeFfi()
    {
        var camera = new Camera2D(FakeEntity(1));

        Assert.Throws<InvalidEntityException>(() => Camera2D.Of(default));
        Assert.Throws<InvalidEntityException>(() => camera.ZoneAnchor = default);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.Zoom = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.FitViewport(Vector2.Zero));
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.FitViewport(new Vector2(-1f, 1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.FitViewport(new Vector2(float.NaN, 1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.FitViewport(new Vector2(1f, float.PositiveInfinity)));
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.BackgroundColor = new Vector4(0f, 0f, 0f, 2f));
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.WorldToScreenPoint(new Vector2(float.NaN, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            camera.ScreenToWorldPoint(new Vector2(0f, float.PositiveInfinity))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ScalingMode = (PixelScalingMode)99);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.FramingMode = (PixelFramingMode)99);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.PixelSnapMode = (PixelSnapMode)99);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.PixelSnapMode = (PixelSnapMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.UpscaleFilter = (PixelUpscaleFilter)99);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.UpscaleFilter = (PixelUpscaleFilter)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ReferenceResolution = new Vector2Int(0, 180));
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ReferenceResolution = new Vector2Int(320, -1));
        Assert.Throws<ArgumentException>(() => camera.TargetTexture = AssetRef<TextureAsset>.From(AssetId.New()));
        Assert.Throws<ArgumentException>(() => camera.TargetTexture = RuntimeTexture.WrapBorrowed(1));
    }

    [Fact]
    public void Camera3D_RejectsInvalidValuesBeforeFfi()
    {
        var camera = new Camera3D(FakeEntity(2));

        Assert.Throws<ArgumentOutOfRangeException>(() => camera.Aspect = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.OrthographicSize = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ClearColor = new Vector4(-0.1f, 0f, 0f, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.Viewport = new CameraViewport(0f, 0f, 0f, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.WorldToScreenPoint(Vector3.Zero, 0f, 100f));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            camera.ScreenToWorldPoint(new Vector3(float.NaN, 0f, 0f), 100f, 100f)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            camera.ScreenPointToRay(new Vector2(float.NaN, 0f), 100f, 100f)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ScreenPointToRay(new Vector2(50f, 50f), 100f, 0f));
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ExposureEv100 = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ExposureCompensation = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ExposureMinEv100 = float.NegativeInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ExposureMaxEv100 = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ExposureDarkToLightSpeed = -1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ExposureLightToDarkSpeed = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ExposureLowPercent = -0.5f);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ExposureHighPercent = 100.5f);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ShutterTime = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.Iso = -100f);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.FocalLength = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.Lens = CameraLens.Default with { FieldOfView = 0f });
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            camera.Lens = CameraLens.Default with { FieldOfView = MathF.PI }
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            camera.Lens = CameraLens.Default with { FieldOfView = float.NaN }
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.Lens = CameraLens.Default with { NearClip = -0.1f });
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.Lens = CameraLens.Default with { FarClip = 0f });
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            camera.Lens = CameraLens.Default with { NearClip = 10f, FarClip = 10f }
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            camera.Lens = CameraLens.Default with { SensorHeight = float.NaN }
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.Lens = CameraLens.Default with { Aperture = 0f });
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.Lens = CameraLens.Default with { FocusDistance = -1f });
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.Lens = CameraLens.Default with { BladeCount = 2 });
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            camera.Lens = CameraLens.Default with { BladeRotation = float.PositiveInfinity }
        );
        Assert.Throws<ArgumentException>(() => camera.TargetTexture = AssetRef<TextureAsset>.From(AssetId.New()));
        Assert.Throws<ArgumentException>(() => camera.TargetTexture = RuntimeTexture.WrapBorrowed(1));
    }

    [Fact]
    public void Camera3D_CutRejectsAnInvalidEntityBeforeFfi()
    {
        var camera = new Camera3D(FakeEntity(3));
        camera.Entity = default;

        Assert.Throws<InvalidEntityException>(() => camera.Cut());
        Assert.Throws<InvalidEntityException>(() => camera.ZoneAnchor = default);
    }

    [Fact]
    public void CameraLens_RoundTripsThroughNativeCameraData()
    {
        var lens = new CameraLens(0.75f, 0.3f, 750.0f, 18.66f, 1.4f, 3.5f, 9, 15.0f);
        var data = default(FfiCamera3D);

        lens.WriteTo(ref data);

        Assert.Equal(lens, CameraLens.FromNative(data));
        Assert.Equal(0.75f, data.LensFieldOfView);
        Assert.Equal(0.3f, data.LensNearClip);
        Assert.Equal(750.0f, data.LensFarClip);
        Assert.Equal(9u, data.LensBladeCount);
    }

    [Fact]
    public void CameraTargetTexture_RoundTripsSupportedKindsAndRefusesUnsupportedOnes()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "camera target texture",
                "acacia_script_harness_install",
                "acacia_script_harness_uninstall",
                "acacia_script_harness_destroy",
                "acacia_script_harness_add_component",
                "acacia_node_create_with_dimension",
                "acacia_camera2d_get",
                "acacia_camera2d_set",
                "acacia_camera3d_get",
                "acacia_camera3d_set",
                "acacia_runtime_render_texture_create",
                "acacia_runtime_render_texture_destroy"
            )
        )
            return;

        using var harness = new ScriptHarness();
        Node node2d = World.CreateNode(NodeDimension.D2);
        Node node3d = World.CreateNode(NodeDimension.D3);
        Camera2D camera2d = harness.AddComponent<Camera2D>(node2d);
        Camera3D camera3d = harness.AddComponent<Camera3D>(node3d);

        using var colorRt = new RuntimeRenderTexture(4, 4, TextureFormat.Rgba8UnormSrgb);
        using var floatRt = new RuntimeRenderTexture(4, 4, TextureFormat.R32Float);
        var runtimeTex = RuntimeTexture.WrapBorrowed(1);
        AssetRef<RenderTextureAsset> rtAsset = AssetRef<RenderTextureAsset>.From(AssetId.New());
        AssetRef<TextureAsset> texAsset = AssetRef<TextureAsset>.From(AssetId.New());

        VerifyCameraTargets(
            () => camera2d.TargetTexture,
            value => camera2d.TargetTexture = value,
            colorRt,
            floatRt,
            runtimeTex,
            rtAsset,
            texAsset
        );
        VerifyCameraTargets(
            () => camera3d.TargetTexture,
            value => camera3d.TargetTexture = value,
            colorRt,
            floatRt,
            runtimeTex,
            rtAsset,
            texAsset
        );
    }

    private static void VerifyCameraTargets(
        Func<TextureRef> getTarget,
        Action<TextureRef> setTarget,
        RuntimeRenderTexture colorRt,
        RuntimeRenderTexture floatRt,
        RuntimeTexture runtimeTex,
        AssetRef<RenderTextureAsset> rtAsset,
        AssetRef<TextureAsset> texAsset
    )
    {
        Assert.Equal(TextureRef.Empty, getTarget());

        TextureRef renderRef = colorRt;
        setTarget(renderRef);
        Assert.Equal(renderRef, getTarget());

        Assert.Throws<ArgumentException>(() => setTarget(texAsset));
        Assert.Throws<ArgumentException>(() => setTarget(runtimeTex));
        Assert.Throws<InvalidOperationException>(() => setTarget(floatRt));
        Assert.Equal(renderRef, getTarget());

        TextureRef assetRef = rtAsset;
        setTarget(assetRef);
        Assert.Equal(assetRef, getTarget());

        setTarget(TextureRef.Empty);
        Assert.Equal(TextureRef.Empty, getTarget());
    }
}
