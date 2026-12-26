using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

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
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.UpscaleFilter = (PixelUpscaleFilter)99);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ReferenceResolution = new Vector2Int(0, 180));
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.ReferenceResolution = new Vector2Int(320, -1));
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
}
