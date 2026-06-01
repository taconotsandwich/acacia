using Acacia.Engine;

using Xunit;

namespace Acacia.Engine.Tests;

public class NodeTests
{
    [Fact]
    public void NodeAsset_With_Zero_Handle_Is_Disposed()
    {
        var asset = new NodeAsset(0);

        Assert.True(asset.IsDisposed);
    }

    [Fact]
    public void NodeAsset_Spawn_Throws_After_Dispose()
    {
        var asset = new NodeAsset(0);

        Assert.Throws<ObjectDisposedException>(() => asset.Spawn());
    }

    [Fact]
    public void NodeAsset_Dispose_Is_Idempotent_For_Disposed_Handle()
    {
        var asset = new NodeAsset(0);

        asset.Dispose();
        Assert.True(asset.IsDisposed);
    }
}
