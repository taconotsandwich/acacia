using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenCallbackDeliveryTests : IDisposable
{
    public TweenCallbackDeliveryTests() => TweenCallbackRegistry.Clear();
    public void Dispose() => TweenCallbackRegistry.Clear();

    [Fact]
    public void ThrowingFirstCallbackDoesNotStrandTheDrainedBatch()
    {
        var records = new FfiTweenCompleted[64];
        int invoked = 0;
        for (int i = 0; i < records.Length; i++)
        {
            int index = i;
            records[i].CallbackId = TweenCallbackRegistry.Register(() =>
            {
                invoked++;
                if (index == 0) throw new InvalidOperationException("first callback");
            });
            records[i].Invoke = 1;
        }

        List<Exception>? failures = null;
        TweenPlugin.DispatchBatch(records, ref failures);

        Assert.Equal(64, invoked);
        Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        Assert.Single(failures!);
        Assert.Equal("first callback", failures![0].Message);

        // A repeated notification cannot invoke an already released delegate.
        TweenPlugin.DispatchBatch(records, ref failures);
        Assert.Equal(64, invoked);
    }

    [Fact]
    public void ReleaseNotificationsRemoveCallbacksWithoutInvokingThem()
    {
        int invoked = 0;
        var records = new FfiTweenCompleted[64];
        for (int i = 0; i < records.Length; i++)
            records[i].CallbackId = TweenCallbackRegistry.Register(() => invoked++);

        List<Exception>? failures = null;
        TweenPlugin.DispatchBatch(records, ref failures);

        Assert.Equal(0, invoked);
        Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        Assert.Null(failures);
    }
}
