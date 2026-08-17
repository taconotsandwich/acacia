using System.Runtime.InteropServices;
using Acacia.Engine.Video;

using Xunit;

namespace Acacia.Engine.Tests;

public class VideoApiTests
{
    [Fact]
    public void FfiVideoEvent_LayoutIsStable()
    {
        Assert.Equal(16, Marshal.SizeOf<FfiVideoEvent>());
        Assert.Equal(0, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.Entity)).ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.DomIndex)).ToInt32());
        Assert.Equal(12, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.EventType)).ToInt32());
    }

    [Fact]
    public void VideoEventTypes_HaveStableDiscriminants()
    {
        Assert.Equal((byte)0, (byte)VideoEventType.Started);
        Assert.Equal((byte)1, (byte)VideoEventType.Finished);
        Assert.Equal((byte)2, (byte)VideoEventType.LoopReached);
        Assert.Equal((byte)3, (byte)VideoEventType.Error);
    }

    [Fact]
    public void VideoEvents_ExposesDrainSurface()
    {
        var type = typeof(VideoEvents);
        Assert.NotNull(type.GetMethod("DrainEvents"));
        Assert.Null(type.GetMethod("ReadEvents"));
    }

    [Fact]
    public void VideoEvents_DispatchNativeEvents()
    {
        Events.ClearForTests();
        var entity = new Entity { Bits = 0x0000_0002_0000_0001UL };

        VideoEvents.DispatchNative(stackalloc FfiVideoEvent[]
        {
            new() { Entity = entity.Bits, DomIndex = 3, EventType = (byte)VideoEventType.LoopReached },
        });
        Events.Swap();

        var events = Events.Read<VideoEvent>();
        Assert.Equal(1, events.Count);
        Assert.Equal(VideoEventType.LoopReached, events[0].Type);
        Assert.Equal(new EntityRef(entity), events[0].Entity);
        Assert.Equal(3u, events[0].DomIndex);
    }

    [Fact]
    public void VideoClipAsset_IsAnAsset()
    {
        Assert.True(typeof(Asset).IsAssignableFrom(typeof(VideoClipAsset)));
    }
}
