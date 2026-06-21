using System.Runtime.InteropServices;

using Xunit;

namespace Acacia.Engine.Tests;

public class VideoApiTests
{
    [Fact]
    public void FfiVideoPlayer_LayoutIsStable()
    {
        Assert.Equal(56, Marshal.SizeOf<FfiVideoPlayer>());
        Assert.Equal(0, Marshal.OffsetOf<FfiVideoPlayer>(nameof(FfiVideoPlayer.Time)).ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiVideoPlayer>(nameof(FfiVideoPlayer.Length)).ToInt32());
        Assert.Equal(16, Marshal.OffsetOf<FfiVideoPlayer>(nameof(FfiVideoPlayer.Texture)).ToInt32());
        Assert.Equal(24, Marshal.OffsetOf<FfiVideoPlayer>(nameof(FfiVideoPlayer.Speed)).ToInt32());
        Assert.Equal(28, Marshal.OffsetOf<FfiVideoPlayer>(nameof(FfiVideoPlayer.FrameRate)).ToInt32());
        Assert.Equal(32, Marshal.OffsetOf<FfiVideoPlayer>(nameof(FfiVideoPlayer.Frame)).ToInt32());
        Assert.Equal(36, Marshal.OffsetOf<FfiVideoPlayer>(nameof(FfiVideoPlayer.FrameCount)).ToInt32());
        Assert.Equal(40, Marshal.OffsetOf<FfiVideoPlayer>(nameof(FfiVideoPlayer.Width)).ToInt32());
        Assert.Equal(44, Marshal.OffsetOf<FfiVideoPlayer>(nameof(FfiVideoPlayer.Height)).ToInt32());
        Assert.Equal(48, Marshal.OffsetOf<FfiVideoPlayer>(nameof(FfiVideoPlayer.Looping)).ToInt32());
        Assert.Equal(49, Marshal.OffsetOf<FfiVideoPlayer>(nameof(FfiVideoPlayer.RenderMode)).ToInt32());
        Assert.Equal(50, Marshal.OffsetOf<FfiVideoPlayer>(nameof(FfiVideoPlayer.DesiredState)).ToInt32());
        Assert.Equal(51, Marshal.OffsetOf<FfiVideoPlayer>(nameof(FfiVideoPlayer.State)).ToInt32());
        Assert.Equal(52, Marshal.OffsetOf<FfiVideoPlayer>(nameof(FfiVideoPlayer.HasClip)).ToInt32());
        Assert.Equal(53, Marshal.OffsetOf<FfiVideoPlayer>(nameof(FfiVideoPlayer.IsPrepared)).ToInt32());
    }

    [Fact]
    public void FfiVideoEvent_LayoutIsStable()
    {
        Assert.Equal(16, Marshal.SizeOf<FfiVideoEvent>());
        Assert.Equal(0, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.Entity)).ToInt32());
        Assert.Equal(8, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.DomIndex)).ToInt32());
        Assert.Equal(12, Marshal.OffsetOf<FfiVideoEvent>(nameof(FfiVideoEvent.EventType)).ToInt32());
    }

    [Fact]
    public void ManagedComponentKind_VideoPlayer_Is61()
    {
        Assert.Equal(61u, (uint)ManagedComponentKind.VideoPlayer);
    }

    [Fact]
    public void VideoPlayer_ExposesTransportSurface()
    {
        var type = typeof(VideoPlayer);
        Assert.True(typeof(Component3D).IsAssignableFrom(type), "VideoPlayer is a 3D component");

        foreach (var method in new[] { "Play", "Pause", "Stop", "Seek", "SeekFrame", "StepForward", "SetClip", "ClearClip" })
        {
            Assert.NotNull(type.GetMethod(method));
        }
        foreach (var property in new[]
                 {
                     "HasClip", "IsPrepared", "IsLooping", "PlaybackSpeed", "Texture",
                     "State", "IsPlaying", "IsPaused", "IsStopped", "Time", "Length", "Progress",
                     "RenderMode", "Frame", "FrameCount", "FrameRate", "Width", "Height",
                 })
        {
            Assert.NotNull(type.GetProperty(property));
        }
        Assert.Null(type.GetProperty("Target"));
        Assert.Null(type.GetProperty("Loop"));
        Assert.Null(type.GetProperty("RuntimeTexture"));
        Assert.Null(type.GetProperty("Position"));
        Assert.Null(type.GetProperty("Duration"));
    }

    [Fact]
    public void VideoRenderMode_HasStableDiscriminants()
    {
        Assert.Equal((byte)0, (byte)VideoRenderMode.MaterialOverride);
        Assert.Equal((byte)1, (byte)VideoRenderMode.ApiOnly);
        Assert.Equal((byte)2, (byte)VideoRenderMode.CameraNearPlane);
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
