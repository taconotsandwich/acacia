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
        Assert.Null(request.Error);
        Assert.Throws<ObjectDisposedException>(() => request.Width);
        Assert.Throws<ObjectDisposedException>(() => request.Height);
        Assert.Throws<ObjectDisposedException>(() => request.GetPixels());
        Assert.Throws<ObjectDisposedException>(() => request.ToTexture());
    }

    [Fact]
    public void ReadbackState_SaysWhyAReadbackHasNoData()
    {
        var pending = new ReadbackState(0, byte.MaxValue);
        Assert.Equal((false, null), (pending.Done, pending.Error));
        var notReady = Assert.Throws<ReadbackException>(() => pending.RequireDone("screen capture"));
        Assert.Equal(ReadbackError.NotReady, notReady.Error);

        var failed = new ReadbackState(2, (byte)ReadbackError.ScreenNotCopyable);
        Assert.Equal((false, ReadbackError.ScreenNotCopyable), (failed.Done, failed.Error));
        var failure = Assert.Throws<ReadbackException>(() => failed.RequireDone("screen capture"));
        Assert.Equal(ReadbackError.ScreenNotCopyable, failure.Error);

        var done = new ReadbackState(1, byte.MaxValue);
        Assert.Equal((true, null), (done.Done, done.Error));
        done.RequireDone("screen capture");
    }
}
