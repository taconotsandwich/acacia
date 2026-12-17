#nullable enable

namespace Acacia.Engine.Video;

/// <summary>Frame events raised by mounted <c>&lt;video&gt;</c> UI surfaces.</summary>
internal static class VideoEvents
{
    internal static void DispatchEngineEvent(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
        VideoEventKind kind = MapEventKind(evt.EventId);
        VideoPlaybackError? error = kind == VideoEventKind.Error ? DecodeError(in evt, payload) : null;
        Events.Send(
            new VideoEvent(
                kind,
                new EntityRef(new Entity { Bits = evt.SourceEntity }),
                new VideoSurface(evt.SourceId),
                evt.Flags != 0,
                evt.U320,
                error
            )
        );
    }

    private static VideoEventKind MapEventKind(ushort eventId) =>
        eventId switch
        {
            EngineEventId.VideoSourceLoading => VideoEventKind.SourceLoading,
            EngineEventId.VideoSourceReplaced => VideoEventKind.SourceReplaced,
            EngineEventId.VideoReady => VideoEventKind.Ready,
            EngineEventId.VideoStarted => VideoEventKind.Started,
            EngineEventId.VideoPaused => VideoEventKind.Paused,
            EngineEventId.VideoStopped => VideoEventKind.Stopped,
            EngineEventId.VideoSeekCompleted => VideoEventKind.SeekCompleted,
            EngineEventId.VideoEnded => VideoEventKind.Ended,
            EngineEventId.VideoLooped => VideoEventKind.Looped,
            EngineEventId.VideoStalled => VideoEventKind.Stalled,
            EngineEventId.VideoError => VideoEventKind.Error,
            _ => throw new InvalidOperationException($"Unknown video engine event id 0x{eventId:X4}."),
        };

    private static VideoPlaybackError? DecodeError(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
        var category = (VideoErrorCategory)checked((byte)evt.U321);
        if (category == VideoErrorCategory.None)
            return null;

        var backend = (VideoBackend)checked((byte)evt.U322);
        EnumGuards.ThrowIfUndefined(category, nameof(VideoPlaybackError.Category));
        EnumGuards.ThrowIfUndefined(backend, nameof(VideoPlaybackError.Backend));
        string message = payload.IsEmpty ? string.Empty : new ArenaSpanReader(payload).ReadString();
        return new VideoPlaybackError(category, backend, evt.U323 != 0, message);
    }
}
