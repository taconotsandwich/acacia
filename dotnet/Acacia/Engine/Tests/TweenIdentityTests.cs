using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenIdentityTests
{
    [Fact]
    public async Task IdentityIsSharedByHandlesSnapshotsObserversAndWaiters()
    {
        if (!NativeFfiFixture.IsAvailable("tween identities", "acacia_tween_clip_play", "acacia_test_world_install")) return;
        Assert.Equal(TweenId.Invalid, TweenHandle.Invalid.Id);
        Assert.False(default(TweenId).IsValid);
        var identities = new HashSet<TweenId>();
        var retained = new List<TweenHandle>();
        for (int session = 0; session < 2; session++)
        {
            ulong world = NativeTestFixtures.acacia_test_world_install();
            Assert.NotEqual(0ul, world);
            try
            {
                TweenPlugin.Initialize(1);
                for (int cycle = 0; cycle < 3; cycle++)
                {
                    var handle = TweenClip.Delay(1).Play();
                    var id = handle.Id;
                    Assert.True(id.IsValid);
                    Assert.True(identities.Add(id));
                    Assert.Equal(id, handle.GetSnapshot()!.Value.Id);
                    TweenId observed = default;
                    handle.OnTerminated(result => observed = result.Id);
                    var wait = handle.WaitAsync();
                    if (cycle == 1) TweenPlugin.Reset();
                    else { handle.Complete(); TweenPlugin.DrainCompletions(); }
                    Assert.Equal(id, observed);
                    Assert.Equal(id, (await wait).Id);
                    Assert.Equal(id, handle.GetSnapshot()!.Value.Result!.Value.Id);
                    retained.Add(handle);
                }
            }
            finally { TweenPlugin.Reset(); Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world)); }
        }
        foreach (var handle in retained)
            Assert.Equal(handle.Id, handle.GetSnapshot()!.Value.Result!.Value.Id);
    }
}
