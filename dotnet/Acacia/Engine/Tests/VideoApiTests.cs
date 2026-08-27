using System.Runtime.InteropServices;
using Acacia.Engine.Video;

using Xunit;

namespace Acacia.Engine.Tests;

public class VideoApiTests
{
    [Fact]
    public void FfiVideoEvent_LayoutIsStable()
    {
        Assert.Equal(24, Marshal.SizeOf<FfiVideoEvent>());
        Assert.Equal(0, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.Entity)).ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.Surface)).ToInt32());
        Assert.Equal(16, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.EventType)).ToInt32());
        Assert.Equal(17, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.ErrorCategory)).ToInt32());
        Assert.Equal(18, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.ErrorBackend)).ToInt32());
        Assert.Equal(19, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.ErrorRetryable)).ToInt32());
        Assert.Equal(20, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.SurfaceStable)).ToInt32());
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
            new()
            {
                Entity = entity.Bits,
                Surface = 0x00AB_CDEF_0000_0001UL,
                EventType = (byte)VideoEventType.LoopReached,
                SurfaceStable = 1,
            },
        });
        Events.Swap();

        var events = Events.Read<VideoEvent>();
        Assert.Equal(1, events.Count);
        Assert.Equal(VideoEventType.LoopReached, events[0].Type);
        Assert.Equal(new EntityRef(entity), events[0].Entity);
        Assert.Equal(0x00AB_CDEF_0000_0001UL, events[0].Surface.Id);
        Assert.True(events[0].SurfaceIsStable);
        Assert.Null(events[0].Error);
    }

    [Fact]
    public void VideoEvents_ErrorEventCarriesItsCategory()
    {
        Events.ClearForTests();
        var entity = new Entity { Bits = 0x0000_0002_0000_0001UL };

        VideoEvents.DispatchNative(stackalloc FfiVideoEvent[]
        {
            new()
            {
                Entity = entity.Bits,
                Surface = 0x00AB_CDEF_0000_0002UL,
                EventType = (byte)VideoEventType.Error,
                ErrorCategory = VideoErrorCategory.Source,
                ErrorBackend = VideoBackend.Unknown,
                ErrorRetryable = 1,
            },
        });
        Events.Swap();

        var events = Events.Read<VideoEvent>();
        Assert.Equal(1, events.Count);
        var error = events[0].Error;
        Assert.NotNull(error);
        Assert.Equal(VideoErrorCategory.Source, error!.Value.Category);
        Assert.Equal(VideoBackend.Unknown, error.Value.Backend);
        Assert.True(error.Value.IsRetryable);
    }

    [Fact]
    public void VideoErrorCategories_HaveStableDiscriminants()
    {
        Assert.Equal((byte)0, (byte)VideoErrorCategory.None);
        Assert.Equal((byte)1, (byte)VideoErrorCategory.Source);
        Assert.Equal((byte)2, (byte)VideoErrorCategory.Unsupported);
        Assert.Equal((byte)3, (byte)VideoErrorCategory.Decode);
        Assert.Equal((byte)4, (byte)VideoErrorCategory.Empty);
    }

    [Fact]
    public void VideoBackends_HaveStableDiscriminants()
    {
        Assert.Equal((byte)0, (byte)VideoBackend.Unknown);
        Assert.Equal((byte)1, (byte)VideoBackend.Av1Software);
        Assert.Equal((byte)2, (byte)VideoBackend.Vulkan);
        Assert.Equal((byte)3, (byte)VideoBackend.VideoToolbox);
        Assert.Equal((byte)4, (byte)VideoBackend.WebCodecs);
    }

    [Fact]
    public void VideoClipAsset_IsAnAsset()
    {
        Assert.True(typeof(Asset).IsAssignableFrom(typeof(VideoClipAsset)));
    }

    /// <summary>
    /// The token an event carries is the one an authored id resolves to, and the
    /// digest behind it is the engine's -- this side never computes one, which
    /// is why this is the one video test that needs the native library.
    /// </summary>
    [Fact]
    public void VideoSurface_ResolvesAnAuthoredIdToTheTokenEventsCarry()
    {
        if (!VideoFfiAvailability.EventsAreAvailable) return;

        var canvas = new EntityRef(new Entity { Bits = 0x0000_0000_0000_0001UL });

        var surface = VideoSurface.ForAuthoredId(canvas, "intro");

        Assert.Equal(0xF564_7EB2_33B5_416BUL, surface.Id);
        Assert.False(surface.IsNone);
        Assert.Equal(surface, VideoSurface.ForAuthoredId(canvas, "intro"));
        Assert.NotEqual(surface, VideoSurface.ForAuthoredId(canvas, "outro"));
        Assert.NotEqual(
            surface,
            VideoSurface.ForAuthoredId(new EntityRef(new Entity { Bits = 2 }), "intro"));
    }

    [Fact]
    public void VideoSurface_NamesNothingWithoutAnId()
    {
        var canvas = new EntityRef(new Entity { Bits = 1 });

        Assert.True(VideoSurface.ForAuthoredId(canvas, string.Empty).IsNone);
        Assert.True(VideoSurface.None.IsNone);
        Assert.Equal(0UL, VideoSurface.None.Id);
        Assert.Throws<ArgumentNullException>(() => VideoSurface.ForAuthoredId(canvas, null!));
    }

    [Fact]
    public void VideoEvents_PositionalSurfaceSaysItWillMove()
    {
        Events.ClearForTests();

        VideoEvents.DispatchNative(stackalloc FfiVideoEvent[]
        {
            new() { Entity = 1, Surface = 42, EventType = (byte)VideoEventType.Started },
        });
        Events.Swap();

        var events = Events.Read<VideoEvent>();
        Assert.Equal(1, events.Count);
        Assert.False(events[0].SurfaceIsStable);
        Assert.Equal(42UL, events[0].Surface.Id);
    }
}
