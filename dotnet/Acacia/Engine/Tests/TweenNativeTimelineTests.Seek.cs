using System.Numerics;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class TweenNativeTimelineTests
{
    [Fact]
    public void SilentSeekKeepsPlaybackActiveAndDoesNotRearmDeliveredMarkers()
    {
        WithWorld(() =>
        {
            var entity = Entity();
            int markers = 0,
                completions = 0;
            var handle = TweenClip
                .To(TweenTargets.LocalPosition3D(entity), Vector3.UnitX * 20, 2)
                .Insert(0.5, TweenClip.Callback(() => markers++))
                .With(Manual)
                .Play()
                .OnComplete(() => completions++);
            TweenPlugin.Advance(0.75);
            Assert.Equal(1, markers);
            handle.Seek(0.25);
            Assert.Equal(2.5f, X(entity));
            TweenPlugin.Advance(0.5);
            Assert.Equal(1, markers);
            handle.Pause();
            handle.SetProgress(1);
            Assert.Equal(20, X(entity));
            Assert.True(handle.IsActive);
            TweenPlugin.DrainCompletions();
            Assert.Equal(0, completions);
            handle.Seek(0);
            handle.Complete();
            TweenPlugin.DrainCompletions();
            Assert.Equal(1, markers);
            Assert.Equal(1, completions);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }
}
