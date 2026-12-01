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

/// <summary>Frame events raised by mounted <c>&lt;video&gt;</c> UI surfaces.</summary>
public static class VideoEvents
{
    internal static void DispatchEngineEvent(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
        VideoEventType type = MapEventType(evt.EventId);
        VideoPlaybackError? error = type == VideoEventType.Error
            ? DecodeError(in evt, payload)
            : null;
        Events.Send(new VideoEvent(
            type,
            new EntityRef(new Entity { Bits = evt.SourceEntity }),
            new VideoSurface(evt.SourceId),
            evt.Flags != 0,
            evt.U320,
            error));
    }

    private static VideoEventType MapEventType(ushort eventId) => eventId switch
    {
        EngineEventId.VideoSourceLoading => VideoEventType.SourceLoading,
        EngineEventId.VideoSourceReplaced => VideoEventType.SourceReplaced,
        EngineEventId.VideoReady => VideoEventType.Ready,
        EngineEventId.VideoStarted => VideoEventType.Started,
        EngineEventId.VideoPaused => VideoEventType.Paused,
        EngineEventId.VideoStopped => VideoEventType.Stopped,
        EngineEventId.VideoSeekCompleted => VideoEventType.SeekCompleted,
        EngineEventId.VideoEnded => VideoEventType.Ended,
        EngineEventId.VideoLooped => VideoEventType.Looped,
        EngineEventId.VideoStalled => VideoEventType.Stalled,
        EngineEventId.VideoError => VideoEventType.Error,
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
