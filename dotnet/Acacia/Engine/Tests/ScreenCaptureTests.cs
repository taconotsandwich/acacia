using Acacia.Engine.Rendering;

using Xunit;

namespace Acacia.Engine.Tests;

public class ScreenCaptureTests
{
    [Fact]
    public void ScreenCaptureRequest_RejectsAZeroHandle()
    {
        Assert.Throws<ArgumentException>(() => new ScreenCaptureRequest(0));
    }

    [Fact]
    public void ScreenCaptureRequest_ReportsNothingOnceReleased()
    {
        var request = new ScreenCaptureRequest(123);

        request.Dispose();
        request.Dispose();

        Assert.False(request.Done);
        Assert.False(request.HasError);
        Assert.Throws<ObjectDisposedException>(() => request.Width);
        Assert.Throws<ObjectDisposedException>(() => request.Height);
        Assert.Throws<ObjectDisposedException>(() => request.GetPixels());
        Assert.Throws<ObjectDisposedException>(() => request.ToTexture());
    }
}
