#nullable enable

using System.Runtime.CompilerServices;

namespace Acacia.Engine.Video;

/// <summary>Everything known about one video surface, read at a single instant.</summary>
/// <remarks>
/// Read together rather than one property at a time. Separate reads can pair a
/// position from before a seek with a state from after it, which describes a
/// moment the engine was never in, and a game branching on that pair acts on a
/// state that never existed.
/// </remarks>
public readonly struct VideoSnapshot
{
    internal VideoSnapshot(in FfiVideoSnapshot native, VideoPlaybackError? error)
    {
        Surface = new VideoSurface(native.Surface);
        SurfaceIsStable = native.SurfaceStable != 0;
        Generation = native.Generation;
        Readiness = native.Readiness;
        State = native.State;
        Position = native.Position;
        Duration = native.Duration;
        Speed = native.Speed;
        IsLooping = native.Looping != 0;
        HasAudio = native.HasAudio != 0;
        Width = native.Width;
        Height = native.Height;
        Backend = native.Backend;
        Error = error;
    }

    /// <summary>Which surface this describes.</summary>
    public VideoSurface Surface { get; }

    /// <summary>
    /// Whether <see cref="Surface"/> survives an edit to the document. See
    /// <see cref="VideoEvent.SurfaceIsStable"/>.
    /// </summary>
    public bool SurfaceIsStable { get; }

    /// <summary>
    /// How many sources this surface has played, counting from one. Zero means
    /// none ever loaded. It counts the surface's sources rather than the
    /// session's, so it keeps counting across a source change.
    /// </summary>
    public uint Generation { get; }

    /// <summary>
    /// Whether there is a picture to show. <see cref="VideoReadiness.Loading"/>
    /// on a surface with no source is not an error -- only
    /// <see cref="VideoReadiness.Failed"/> is, and it comes with
    /// <see cref="Error"/>.
    /// </summary>
    public VideoReadiness Readiness { get; }

    public VideoPlaybackState State { get; }

    /// <summary>Seconds from the start of the clip.</summary>
    public double Position { get; }

    /// <summary>Seconds the clip runs for, or zero when nothing is loaded.</summary>
    public double Duration { get; }

    /// <summary>The rate the clip plays at, where one is its authored rate.</summary>
    public float Speed { get; }

    public bool IsLooping { get; }

    /// <summary>Whether the clip carries an audio track at all.</summary>
    public bool HasAudio { get; }

    public uint Width { get; }

    public uint Height { get; }

    /// <summary>
    /// The backend decoding this surface, chosen per device rather than per
    /// build. <see cref="VideoBackend.Unknown"/> when nothing is loaded.
    /// </summary>
    public VideoBackend Backend { get; }

    /// <summary>
    /// Why the surface has no picture, when it failed. This outlives the
    /// session that carried it, so a source that never loaded still says why.
    /// </summary>
    public VideoPlaybackError? Error { get; }
}

public readonly partial struct VideoSurface
{
    /// <summary>
    /// Read everything about this surface at one instant.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// The document holds no surface answering to this token. Use
    /// <see cref="TryGetSnapshot"/> for a token that may have gone stale --
    /// an element removed from its document takes its surface with it.
    /// </exception>
    public VideoSnapshot GetSnapshot()
    {
        if (!TryReadSnapshot(out var snapshot, out var status))
            throw new InvalidOperationException(
                NativeErrors.Describe("Video snapshot failed", status));
        return snapshot;
    }

    /// <summary>
    /// Read everything about this surface at one instant, reporting whether the
    /// document still holds it rather than throwing when it does not.
    /// </summary>
    public bool TryGetSnapshot(out VideoSnapshot snapshot) =>
        TryReadSnapshot(out snapshot, out _);

    /// <summary>Play, restarting from zero when the clip had reached its end.</summary>
    public void Play() => Command(NativeMethods.acacia_video_play(Id), "Video play failed");

    /// <summary>Hold on the frame being shown.</summary>
    public void Pause() => Command(NativeMethods.acacia_video_pause(Id), "Video pause failed");

    /// <summary>Stop and reset the position to zero.</summary>
    public void Stop() => Command(NativeMethods.acacia_video_stop(Id), "Video stop failed");

    /// <summary>
    /// Ask to move to <paramref name="seconds"/>. The move lands on the next
    /// update, and successive asks before then collapse to the last one.
    /// </summary>
    public void Seek(double seconds) =>
        Command(NativeMethods.acacia_video_seek(Id, seconds), "Video seek failed");

    /// <summary>Set whether the clip restarts when it reaches the end.</summary>
    public void SetLooping(bool looping) =>
        Command(
            NativeMethods.acacia_video_set_looping(Id, looping ? (byte)1 : (byte)0),
            "Video set looping failed");

    /// <summary>Set the rate the clip plays at.</summary>
    public void SetSpeed(float speed) =>
        Command(NativeMethods.acacia_video_set_speed(Id, speed), "Video set speed failed");

    /// <summary>
    /// Play <paramref name="src"/> here instead of the source the element's
    /// markup names.
    /// </summary>
    /// <remarks>
    /// The clip opens on the next update -- the same boundary a markup change is
    /// honoured on -- and the request holds until the markup names a different
    /// source, at which point the document wins again.
    /// </remarks>
    public unsafe void SetSource(string src)
    {
        ArgumentException.ThrowIfNullOrEmpty(src);

        int byteCount = RuntimeReferenceGuards.StrictUtf8.GetByteCount(src);
        Span<byte> bytes = byteCount <= StackSourceBytes
            ? stackalloc byte[byteCount]
            : new byte[byteCount];
        RuntimeReferenceGuards.StrictUtf8.GetBytes(src, bytes);

        fixed (byte* ptr = bytes)
            Command(
                NativeMethods.acacia_video_set_source(Id, (nint)ptr, bytes.Length),
                "Video set source failed");
    }

    /// <summary>
    /// Show nothing here, whatever the markup says. The surface stays
    /// addressable and keeps its history, so it can be given another source.
    /// </summary>
    public void ClearSource() =>
        Command(NativeMethods.acacia_video_clear_source(Id), "Video clear source failed");

    private unsafe bool TryReadSnapshot(out VideoSnapshot snapshot, out StatusCode status)
    {
        FfiVideoSnapshot native;
        status = NativeMethods.acacia_video_read_snapshot(Id, (nint)(&native));
        if (status != StatusCode.Ok)
        {
            snapshot = default;
            return false;
        }

        EnumGuards.ThrowIfUndefined(native.Readiness, nameof(VideoSnapshot.Readiness));
        EnumGuards.ThrowIfUndefined(native.State, nameof(VideoSnapshot.State));
        EnumGuards.ThrowIfUndefined(native.Backend, nameof(VideoSnapshot.Backend));
        snapshot = new VideoSnapshot(native, ReadError(native));
        return true;
    }

    private static VideoPlaybackError? ReadError(in FfiVideoSnapshot native)
    {
        if (native.ErrorCategory == VideoErrorCategory.None)
            return null;

        EnumGuards.ThrowIfUndefined(native.ErrorCategory, nameof(VideoPlaybackError.Category));
        EnumGuards.ThrowIfUndefined(native.ErrorBackend, nameof(VideoPlaybackError.Backend));
        return new VideoPlaybackError(
            native.ErrorCategory,
            native.ErrorBackend,
            native.ErrorRetryable != 0,
            ReadMessage());
    }

    /// The failure text lives in a native buffer that the next snapshot
    /// replaces, so it is read while the snapshot that parked it is current.
    private static unsafe string ReadMessage()
    {
        Span<byte> buffer = stackalloc byte[MessageBufferSize];
        int required;
        fixed (byte* ptr = buffer)
            required = NativeMethods.acacia_video_snapshot_message((nint)ptr, buffer.Length);

        // One byte is the null terminator alone; anything less is a rejection.
        if (required <= 1)
            return string.Empty;
        if (required <= buffer.Length)
            return RuntimeReferenceGuards.StrictUtf8.GetString(buffer[..(required - 1)]);

        var heap = new byte[required];
        fixed (byte* ptr = heap)
            required = NativeMethods.acacia_video_snapshot_message((nint)ptr, heap.Length);
        return required <= 1
            ? string.Empty
            : RuntimeReferenceGuards.StrictUtf8.GetString(heap.AsSpan(0, required - 1));
    }

    /// <summary>
    /// A command on a surface with no clip is accepted and does nothing: the
    /// snapshot already says why it is not playing. Only a token the document
    /// answers to nothing for is a failure.
    /// </summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static void Command(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }

    /// Longer than the paths that make up nearly every source; anything longer
    /// falls back to the heap.
    private const int StackSourceBytes = 512;

    /// Long enough for the paths and decoder messages that make up nearly every
    /// failure text.
    private const int MessageBufferSize = 512;
}
