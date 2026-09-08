using System.Runtime.InteropServices;
using Acacia.Engine.Video;

using Xunit;

namespace Acacia.Engine.Tests;

public class VideoApiTests
{
    [Fact]
    public void FfiVideoEvent_LayoutIsStable()
    {
        Assert.Equal(32, Marshal.SizeOf<FfiVideoEvent>());
        Assert.Equal(0, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.Entity)).ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.Surface)).ToInt32());
        Assert.Equal(16, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.EventType)).ToInt32());
        Assert.Equal(17, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.ErrorCategory)).ToInt32());
        Assert.Equal(18, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.ErrorBackend)).ToInt32());
        Assert.Equal(19, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.ErrorRetryable)).ToInt32());
        Assert.Equal(20, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.SurfaceStable)).ToInt32());
        Assert.Equal(24, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.Generation)).ToInt32());
        Assert.Equal(28, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.AbiVersion)).ToInt32());
    }

    [Fact]
    public void VideoAbi_RejectsVersionsOutsideTheFirstContract()
    {
        Assert.Equal(1u, VideoAbi.V1);

        foreach ((uint version, string reason) in new[]
        {
            (0u, "predates first supported version"),
            (VideoAbi.V1 + 1, "is newer than supported version"),
        })
        {
            var exception = Assert.Throws<InvalidOperationException>(
                () => VideoAbi.Validate(version, nameof(FfiVideoEvent)));
            Assert.Contains($"version {version}", exception.Message);
            Assert.Contains($"version {VideoAbi.V1}", exception.Message);
            Assert.Contains(reason, exception.Message);
        }
    }

    [Fact]
    public void VideoEvent_RejectsAbiBeforeReadingDiscriminants()
    {
        FfiVideoEvent[] nativeEvents =
        [
            new()
            {
                EventType = (VideoEventType)byte.MaxValue,
                AbiVersion = VideoAbi.V1 + 1,
            },
        ];

        var exception = Assert.Throws<InvalidOperationException>(
            () => VideoEvents.DispatchNative(nativeEvents));
        Assert.Contains($"version {VideoAbi.V1 + 1}", exception.Message);
        Assert.Contains($"version {VideoAbi.V1}", exception.Message);
    }

    /// <summary>
    /// The order is the order the kinds were added, not the lifecycle order the
    /// engine declares them in. A saved recording or a shipped game reads these
    /// bytes, so the four that were here first keep the values they had.
    /// </summary>
    [Fact]
    public void VideoEventTypes_HaveStableDiscriminants()
    {
        Assert.Equal((byte)0, (byte)VideoEventType.Started);
        Assert.Equal((byte)1, (byte)VideoEventType.Ended);
        Assert.Equal((byte)2, (byte)VideoEventType.Looped);
        Assert.Equal((byte)3, (byte)VideoEventType.Error);
        Assert.Equal((byte)4, (byte)VideoEventType.SourceLoading);
        Assert.Equal((byte)5, (byte)VideoEventType.SourceReplaced);
        Assert.Equal((byte)6, (byte)VideoEventType.Ready);
        Assert.Equal((byte)7, (byte)VideoEventType.Paused);
        Assert.Equal((byte)8, (byte)VideoEventType.Stopped);
        Assert.Equal((byte)9, (byte)VideoEventType.SeekCompleted);
        Assert.Equal((byte)10, (byte)VideoEventType.Stalled);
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
                EventType = VideoEventType.Looped,
                SurfaceStable = 1,
                Generation = 3,
                AbiVersion = VideoAbi.V1,
            },
        });
        Events.Swap();

        var events = Events.Read<VideoEvent>();
        Assert.Equal(1, events.Count);
        Assert.Equal(VideoEventType.Looped, events[0].Type);
        Assert.Equal(new EntityRef(entity), events[0].Entity);
        Assert.Equal(0x00AB_CDEF_0000_0001UL, events[0].Surface.Id);
        Assert.True(events[0].SurfaceIsStable);
        Assert.Equal(3u, events[0].Generation);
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
                EventType = VideoEventType.Error,
                ErrorCategory = VideoErrorCategory.Source,
                ErrorBackend = VideoBackend.Unknown,
                ErrorRetryable = 1,
                AbiVersion = VideoAbi.V1,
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
        Assert.Equal((byte)5, (byte)VideoErrorCategory.Presentation);
        Assert.Equal((byte)6, (byte)VideoErrorCategory.Capacity);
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
    public void FfiVideoSnapshot_LayoutIsStable()
    {
        Assert.Equal(88, Marshal.SizeOf<FfiVideoSnapshot>());
        Assert.Equal(0, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.Surface)).ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.Position)).ToInt32());
        Assert.Equal(16, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.Duration)).ToInt32());
        Assert.Equal(24, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.Speed)).ToInt32());
        Assert.Equal(28, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.Width)).ToInt32());
        Assert.Equal(32, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.Height)).ToInt32());
        Assert.Equal(36, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.Generation)).ToInt32());
        Assert.Equal(40, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.Readiness)).ToInt32());
        Assert.Equal(41, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.State)).ToInt32());
        Assert.Equal(42, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.Looping)).ToInt32());
        Assert.Equal(43, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.HasAudio)).ToInt32());
        Assert.Equal(44, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.SurfaceStable)).ToInt32());
        Assert.Equal(45, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.Backend)).ToInt32());
        Assert.Equal(46, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.ErrorCategory)).ToInt32());
        Assert.Equal(47, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.ErrorBackend)).ToInt32());
        Assert.Equal(48, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.ErrorRetryable)).ToInt32());

        // The audio settings were appended rather than grouped with HasAudio, so
        // every offset above is the one it was before they existed. The three
        // bytes land in tail padding the 56-byte record already carried.
        Assert.Equal(49, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.AudioMuted)).ToInt32());
        Assert.Equal(50, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.AudioEnabled)).ToInt32());
        Assert.Equal(51, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.AudioPriority)).ToInt32());
        Assert.Equal(52, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.AudioVolume)).ToInt32());
        Assert.Equal(56, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.AudioBus)).ToInt32());

        // The presentation was appended after them for the same reason. The
        // 64-byte record had no padding left, so these three take fresh space.
        Assert.Equal(60, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.Fit)).ToInt32());
        Assert.Equal(64, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.AlignX)).ToInt32());
        Assert.Equal(68, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.AlignY)).ToInt32());

        // And the stop behaviour after those, for the third time and the same
        // reason: the record had no room for a byte anywhere an offset already
        // asserted would have stayed put. The record is 8-aligned, so one byte
        // leaves room for the aligned ABI version, and the underrun counter
        // starts at 80 where a ulong has to.
        Assert.Equal(72, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.PosterWhenStopped)).ToInt32());
        Assert.Equal(76, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.AbiVersion)).ToInt32());
        Assert.Equal(80, Marshal.OffsetOf<FfiVideoSnapshot>(nameof(FfiVideoSnapshot.AudioUnderrunFrames)).ToInt32());
    }

    [Fact]
    public void VideoSnapshot_ReportsCumulativeAudioUnderruns()
    {
        var native = new FfiVideoSnapshot { AbiVersion = VideoAbi.V1, AudioUnderrunFrames = 123 };

        var snapshot = new VideoSnapshot(native, null);

        Assert.Equal(123UL, snapshot.AudioUnderrunFrames);
    }

    [Fact]
    public void VideoSnapshot_RejectsAbiBeforeReadingDiscriminants()
    {
        var native = new FfiVideoSnapshot
        {
            Readiness = (VideoReadiness)byte.MaxValue,
            AbiVersion = VideoAbi.V1 + 1,
        };

        var exception = Assert.Throws<InvalidOperationException>(
            () => VideoSnapshot.ValidateNative(native));
        Assert.Contains($"version {VideoAbi.V1 + 1}", exception.Message);
        Assert.Contains($"version {VideoAbi.V1}", exception.Message);
    }

    [Fact]
    public void VideoTransportEnums_HaveStableDiscriminants()
    {
        Assert.Equal((byte)0, (byte)VideoReadiness.Loading);
        Assert.Equal((byte)1, (byte)VideoReadiness.Ready);
        Assert.Equal((byte)2, (byte)VideoReadiness.Failed);

        Assert.Equal((byte)0, (byte)VideoPlaybackState.Stopped);
        Assert.Equal((byte)1, (byte)VideoPlaybackState.Playing);
        Assert.Equal((byte)2, (byte)VideoPlaybackState.Paused);

        Assert.Equal((byte)0, (byte)VideoFit.Contain);
        Assert.Equal((byte)1, (byte)VideoFit.Cover);
        Assert.Equal((byte)2, (byte)VideoFit.Stretch);
        Assert.Equal((byte)3, (byte)VideoFit.Native);
    }

    /// <summary>
    /// There is no engine world in this process, so what a real call proves here
    /// is that the binding reaches the export and reports a failure rather than
    /// inventing a snapshot. A surface a game cannot reach must never read as a
    /// stopped one.
    /// </summary>
    [Fact]
    public void VideoSurface_SnapshotReportsFailureRatherThanInventingOne()
    {
        if (!VideoFfiAvailability.ControlIsAvailable) return;

        var surface = VideoSurface.ForAuthoredId(
            new EntityRef(new Entity { Bits = 1 }),
            "intro");

        Assert.False(surface.TryGetSnapshot(out _));
        Assert.Throws<InvalidOperationException>(() => surface.GetSnapshot());
        Assert.Throws<InvalidOperationException>(surface.Play);
        Assert.Throws<InvalidOperationException>(() => surface.Seek(1.0));
        Assert.Throws<InvalidOperationException>(() => surface.SetSource("clip.webm"));

        // The audio settings apply to a surface with no clip, but not to one the
        // document does not hold at all -- which is what this surface is.
        Assert.Throws<InvalidOperationException>(() => surface.SetVolume(0.5f));
        Assert.Throws<InvalidOperationException>(() => surface.SetMuted(true));
        Assert.Throws<InvalidOperationException>(() => surface.SetAudioEnabled(false));
        Assert.Throws<InvalidOperationException>(() => surface.SetAudioBus(1));
        Assert.Throws<InvalidOperationException>(() => surface.SetAudioPriority(10));

        // The presentation belongs to the surface the same way, and answers the
        // same for one that is not there.
        Assert.Throws<InvalidOperationException>(() => surface.SetFit(VideoFit.Cover));
        Assert.Throws<InvalidOperationException>(() => surface.SetAlignment(0f, 1f));
        Assert.Throws<InvalidOperationException>(() => surface.SetPosterWhenStopped(true));
        Assert.Throws<InvalidOperationException>(() => surface.SetPoster("ui/loading.png"));
        Assert.Throws<InvalidOperationException>(() => surface.SetErrorPoster("ui/broken.png"));

        // Naming no still is a call like any other, so it reaches the export and
        // fails there rather than being answered locally.
        Assert.Throws<InvalidOperationException>(() => surface.SetPoster(null));
    }

    [Fact]
    public void VideoSurface_RejectsASourceItCannotSend()
    {
        var surface = VideoSurface.ForAuthoredId(new EntityRef(new Entity { Bits = 1 }), "intro");

        Assert.Throws<ArgumentNullException>(() => surface.SetSource(null!));
        Assert.Throws<ArgumentException>(() => surface.SetSource(string.Empty));
    }

    [Fact]
    public void VideoEvents_PositionalSurfaceSaysItWillMove()
    {
        Events.ClearForTests();

        VideoEvents.DispatchNative(stackalloc FfiVideoEvent[]
        {
            new()
            {
                Entity = 1,
                Surface = 42,
                EventType = VideoEventType.Started,
                AbiVersion = VideoAbi.V1,
            },
        });
        Events.Swap();

        var events = Events.Read<VideoEvent>();
        Assert.Equal(1, events.Count);
        Assert.False(events[0].SurfaceIsStable);
        Assert.Equal(42UL, events[0].Surface.Id);
    }
}
