#nullable enable

namespace Acacia.Engine.Video;

public enum VideoEventType : byte
{
    Started = 0,
    Finished = 1,
    LoopReached = 2,
    Error = 3,
}

/// <summary>Why one video surface stopped playing.</summary>
public readonly struct VideoPlaybackError
{
    internal VideoPlaybackError(
        VideoErrorCategory category,
        VideoBackend backend,
        bool isRetryable,
        string message)
    {
        Category = category;
        Backend = backend;
        IsRetryable = isRetryable;
        Message = message;
    }

    /// <summary>
    /// What kind of failure this is. Branch on this rather than on
    /// <see cref="Message"/>, whose wording is not part of the contract.
    /// </summary>
    public VideoErrorCategory Category { get; }

    /// <summary>
    /// Which decode backend produced the failure, or
    /// <see cref="VideoBackend.Unknown"/> when it happened before one was
    /// chosen -- a clip that never loaded has no backend.
    /// </summary>
    public VideoBackend Backend { get; }

    /// <summary>
    /// Whether asking again could plausibly succeed with nothing else changing.
    /// Answered natively so this side never has to keep its own copy of which
    /// categories are worth retrying.
    /// </summary>
    public bool IsRetryable { get; }

    /// <summary>Diagnostic text. Empty when the source carried none.</summary>
    public string Message { get; }
}

public readonly struct VideoEvent
{
    internal VideoEvent(VideoEventType type, EntityRef entity, uint domIndex, VideoPlaybackError? error)
    {
        Type = type;
        Entity = entity;
        DomIndex = domIndex;
        Error = error;
    }

    public VideoEventType Type { get; }
    public EntityRef Entity { get; }
    public uint DomIndex { get; }

    /// <summary>
    /// The failure, when <see cref="Type"/> is <see cref="VideoEventType.Error"/>.
    /// Null for every other event.
    /// </summary>
    public VideoPlaybackError? Error { get; }

    public Node? Node => Entity.Node;
}

public static class VideoEvents
{
    private const int ChunkSize = 64;

    /// Long enough for the paths and decoder messages that make up nearly every
    /// failure text; anything longer falls back to a heap buffer.
    private const int MessageBufferSize = 512;

    public static IReadOnlyList<VideoEvent> DrainEvents()
    {
        var result = new List<VideoEvent>();
        Span<FfiVideoEvent> nativeEvents = stackalloc FfiVideoEvent[ChunkSize];

        while (true)
        {
            int count;
            unsafe
            {
                fixed (FfiVideoEvent* ptr = nativeEvents)
                    count = NativeMethods.acacia_video_events_read((nint)ptr, nativeEvents.Length);
            }

            if (count < 0)
                throw new InvalidOperationException("Native video event drain failed.");

            // Failure messages live in a native buffer that the next drain
            // replaces, so they are read here rather than deferred.
            AppendNativeEvents(result, nativeEvents[..count], withMessages: true);

            if (count < ChunkSize)
                return result;
        }
    }

    internal static void DrainAndDispatch()
    {
        foreach (var videoEvent in DrainEvents())
            Events.Send(videoEvent);
    }

    internal static void DispatchNative(ReadOnlySpan<FfiVideoEvent> nativeEvents)
    {
        foreach (var videoEvent in ConvertNativeEvents(nativeEvents))
            Events.Send(videoEvent);
    }

    private static IReadOnlyList<VideoEvent> ConvertNativeEvents(ReadOnlySpan<FfiVideoEvent> nativeEvents)
    {
        var result = new List<VideoEvent>(nativeEvents.Length);
        // These events did not come from a drain, so there is no native message
        // buffer to index into: they carry their structured fields and no text.
        AppendNativeEvents(result, nativeEvents, withMessages: false);
        return result;
    }

    private static void AppendNativeEvents(
        List<VideoEvent> result,
        ReadOnlySpan<FfiVideoEvent> nativeEvents,
        bool withMessages)
    {
        for (int index = 0; index < nativeEvents.Length; index++)
        {
            var native = nativeEvents[index];
            var type = (VideoEventType)native.EventType;
            EnumGuards.ThrowIfUndefined(type, nameof(VideoEvent.Type));
            result.Add(new VideoEvent(
                type,
                new EntityRef(new Entity { Bits = native.Entity }),
                native.DomIndex,
                ReadError(native, withMessages ? index : -1)));
        }
    }

    private static VideoPlaybackError? ReadError(in FfiVideoEvent native, int messageIndex)
    {
        if (native.ErrorCategory == VideoErrorCategory.None)
            return null;

        EnumGuards.ThrowIfUndefined(native.ErrorCategory, nameof(VideoPlaybackError.Category));
        EnumGuards.ThrowIfUndefined(native.ErrorBackend, nameof(VideoPlaybackError.Backend));
        return new VideoPlaybackError(
            native.ErrorCategory,
            native.ErrorBackend,
            native.ErrorRetryable != 0,
            messageIndex < 0 ? string.Empty : ReadMessage(messageIndex));
    }

    private static unsafe string ReadMessage(int index)
    {
        Span<byte> buffer = stackalloc byte[MessageBufferSize];
        int required;
        fixed (byte* ptr = buffer)
            required = NativeMethods.acacia_video_event_message(index, (nint)ptr, buffer.Length);

        // One byte is the null terminator alone; anything less is a rejection.
        if (required <= 1)
            return string.Empty;
        if (required <= buffer.Length)
            return RuntimeReferenceGuards.StrictUtf8.GetString(buffer[..(required - 1)]);

        var heap = new byte[required];
        fixed (byte* ptr = heap)
            required = NativeMethods.acacia_video_event_message(index, (nint)ptr, heap.Length);
        return required <= 1
            ? string.Empty
            : RuntimeReferenceGuards.StrictUtf8.GetString(heap.AsSpan(0, required - 1));
    }
}
