using Acacia.Engine.Animation;
using Acacia.Engine.Animation3D;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AnimationCheckpointTests
{
    [Fact]
    public void ReleasedCheckpointCannotBePolledOrRestored()
    {
        using var checkpoint = new AnimationCheckpoint(0);
        checkpoint.Dispose();
        checkpoint.Dispose();
        Assert.Throws<ObjectDisposedException>(() => checkpoint.IsReady);
        Assert.Throws<ObjectDisposedException>(() => checkpoint.RequestRestore());
    }
}
