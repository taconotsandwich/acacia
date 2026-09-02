#nullable enable

namespace Acacia.Engine.Video;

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

/// <summary>Names one video surface: a canvas and the element on it.</summary>
/// <remarks>
/// A digest of the surface's identity rather than its position, so it survives
/// a document reorder and a hot reload, and the same surface answers to the
/// same value on the next run. Reach one for an element you authored with
/// <see cref="ForAuthoredId"/> and compare it against the surface an event
/// carries.
/// </remarks>
public readonly partial struct VideoSurface : IEquatable<VideoSurface>
{
    internal VideoSurface(ulong id) => Id = id;

    /// <summary>Names no surface. This is what a default value is.</summary>
    public static VideoSurface None => default;

    /// <summary>The value as the engine and the ABI spell it.</summary>
    public ulong Id { get; }

    public bool IsNone => Id == 0;

    /// <summary>
    /// The surface for the element carrying <paramref name="id"/> on
    /// <paramref name="canvas"/>. Returns <see cref="None"/> for an empty id.
    /// </summary>
    /// <remarks>
    /// The digest is computed natively rather than mirrored here, so the two
    /// sides cannot drift into disagreeing about what a name means. Only an
    /// element with an authored id can be named: one without is keyed by where
    /// it sits in its document, which is not something to hold on to.
    /// </remarks>
    public static unsafe VideoSurface ForAuthoredId(EntityRef canvas, string id)
    {
        ArgumentNullException.ThrowIfNull(id);
        if (id.Length == 0)
            return None;

        int byteCount = RuntimeReferenceGuards.StrictUtf8.GetByteCount(id);
        Span<byte> bytes = byteCount <= StackIdBytes
            ? stackalloc byte[byteCount]
            : new byte[byteCount];
        RuntimeReferenceGuards.StrictUtf8.GetBytes(id, bytes);

        fixed (byte* ptr = bytes)
            return new VideoSurface(
                NativeMethods.acacia_video_surface_token(canvas.Inner.Bits, (nint)ptr, bytes.Length));
    }

    public bool Equals(VideoSurface other) => Id == other.Id;
    public override bool Equals(object? obj) => obj is VideoSurface other && Equals(other);
    public override int GetHashCode() => Id.GetHashCode();
    public override string ToString() => $"VideoSurface({Id:X16})";

    public static bool operator ==(VideoSurface left, VideoSurface right) => left.Equals(right);
    public static bool operator !=(VideoSurface left, VideoSurface right) => !left.Equals(right);

    /// Longer than any element id worth authoring; a longer one still works,
    /// off the heap.
    private const int StackIdBytes = 256;
}

public readonly struct VideoEvent
{
    internal VideoEvent(
        VideoEventType type,
        EntityRef entity,
        VideoSurface surface,
        bool surfaceIsStable,
        uint generation,
        VideoPlaybackError? error)
    {
        Type = type;
        Entity = entity;
        Surface = surface;
        SurfaceIsStable = surfaceIsStable;
        Generation = generation;
        Error = error;
    }

    public VideoEventType Type { get; }

    /// <summary>The canvas the surface lives on.</summary>
    public EntityRef Entity { get; }

    /// <summary>Which video surface this is about.</summary>
    public VideoSurface Surface { get; }

    /// <summary>
    /// Whether <see cref="Surface"/> survives an edit to the document. False
    /// means the element carries no authored id, so it is named by where it
    /// sits and reordering the document moves the name with it -- worth
    /// comparing within a frame, never worth storing.
    /// </summary>
    public bool SurfaceIsStable { get; }

    /// <summary>
    /// Which of the surface's sources this is about, counting from one. Zero
    /// means none ever loaded. An event drained a frame late is otherwise
    /// indistinguishable from one about the clip that replaced it.
    /// </summary>
    public uint Generation { get; }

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
                    count = NativeMethods.acacia_video_events_read(
                        VideoAbi.V1,
                        (nint)ptr,
                        nativeEvents.Length);
            }

            if (count < 0)
                throw new InvalidOperationException(
                    NativeErrors.Describe("Native video event drain failed"));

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
            VideoAbi.Validate(native.AbiVersion, nameof(FfiVideoEvent));
            EnumGuards.ThrowIfUndefined(native.EventType, nameof(VideoEvent.Type));
            result.Add(new VideoEvent(
                native.EventType,
                new EntityRef(new Entity { Bits = native.Entity }),
                new VideoSurface(native.Surface),
                native.SurfaceStable != 0,
                native.Generation,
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
