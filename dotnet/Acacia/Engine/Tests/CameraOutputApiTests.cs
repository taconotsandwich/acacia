using Xunit;

namespace Acacia.Engine.Tests;

public class CameraOutputApiTests
{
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
        Assert.Equal(RenderTexture.Format.Rgba16Float, descriptor.Format);
        Assert.True(descriptor.IsHdr);
    }

    [Fact]
    public void RenderTextureDescriptor_RejectsInvalidSize()
    {
        Assert.Throws<ArgumentException>(() => new RenderTextureDescriptor(0, 1080));
        Assert.Throws<ArgumentException>(() => new RenderTextureDescriptor(1920, -1));
    }
}
