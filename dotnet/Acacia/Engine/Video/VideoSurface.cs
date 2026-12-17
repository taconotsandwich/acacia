using System.Runtime.CompilerServices;
#nullable enable

namespace Acacia.Engine.Video;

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
        Span<byte> bytes = byteCount <= StackIdBytes ? stackalloc byte[byteCount] : new byte[byteCount];
        RuntimeReferenceGuards.StrictUtf8.GetBytes(id, bytes);

        fixed (byte* ptr = bytes)
            return new VideoSurface(
                NativeMethods.acacia_video_surface_token(canvas.Inner.Bits, (nint)ptr, bytes.Length)
            );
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

    /// <summary>
    /// Read everything about this surface at one instant.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// The document holds no surface answering to this token. An element
    /// removed from its document takes its surface with it, so a token held
    /// past removal throws here.
    /// </exception>
    public VideoSnapshot GetSnapshot()
    {
        if (!TryReadSnapshot(out var snapshot, out var status))
            throw new InvalidOperationException(NativeErrors.Describe("Video snapshot failed", status));
        return snapshot;
    }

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
    public void Seek(double seconds) => Command(NativeMethods.acacia_video_seek(Id, seconds), "Video seek failed");

    /// <summary>Set whether the clip restarts when it reaches the end.</summary>
    public void SetLooping(bool looping) =>
        Command(NativeMethods.acacia_video_set_looping(Id, looping ? (byte)1 : (byte)0), "Video set looping failed");

    /// <summary>Set the rate the clip plays at.</summary>
    public void SetSpeed(float speed) =>
        Command(NativeMethods.acacia_video_set_speed(Id, speed), "Video set speed failed");

    /// <summary>
    /// Set the linear gain, where one is the clip as authored. Not capped
    /// there; negative and non-finite values are refused.
    /// </summary>
    /// <remarks>
    /// This and the four below belong to the surface rather than to the clip on
    /// it, so unlike the transport they apply to a surface with no clip and
    /// survive a source change. They reach the mixer on the next update.
    /// </remarks>
    public void SetVolume(float volume) =>
        Command(NativeMethods.acacia_video_set_volume(Id, volume), "Video set volume failed");

    /// <summary>
    /// Silence the surface without giving up its mixer voice, so the clock it
    /// follows keeps running and unmuting does not have to find the picture
    /// again. <see cref="SetAudioEnabled"/> is the one that releases the voice.
    /// </summary>
    public void SetMuted(bool muted) =>
        Command(NativeMethods.acacia_video_set_muted(Id, muted ? (byte)1 : (byte)0), "Video set muted failed");

    /// <summary>
    /// Set whether the surface routes audio to the mixer at all. Switching it
    /// off releases the voice, and playback then follows engine time.
    /// </summary>
    public void SetAudioEnabled(bool enabled) =>
        Command(
            NativeMethods.acacia_video_set_audio_enabled(Id, enabled ? (byte)1 : (byte)0),
            "Video set audio enabled failed"
        );

    /// <summary>
    /// Set the mixer bus the voice plays on; zero is the master bus. A bus is
    /// chosen when a voice starts, so this restarts a running one.
    /// </summary>
    public void SetAudioBus(uint bus) =>
        Command(NativeMethods.acacia_video_set_audio_bus(Id, bus), "Video set audio bus failed");

    /// <summary>
    /// Set what the voice is worth when the mixer runs out of them. Restarts a
    /// running voice the way the bus does.
    /// </summary>
    public void SetAudioPriority(byte priority) =>
        Command(NativeMethods.acacia_video_set_audio_priority(Id, priority), "Video set audio priority failed");

    /// <summary>
    /// Set how the picture is scaled into the box the layout gave this surface.
    /// </summary>
    /// <remarks>
    /// This and <see cref="SetAlignment"/> belong to the surface for the reason
    /// the audio settings do, so they apply to a surface with no clip and
    /// survive a source change. They are read by the next frame drawn rather
    /// than by the next update, since nothing in playback consults them.
    /// </remarks>
    public void SetFit(VideoFit fit) =>
        Command(NativeMethods.acacia_video_set_fit(Id, (byte)fit), "Video set fit failed");

    /// <summary>
    /// Set where the picture sits on each axis when the fit leaves slack, from
    /// zero at the left and top edge to one at the right and bottom.
    /// </summary>
    public void SetAlignment(float x, float y) =>
        Command(NativeMethods.acacia_video_set_alignment(Id, x, y), "Video set alignment failed");

    /// <summary>
    /// Set whether stopping returns this surface to its poster rather than
    /// leaving a picture on it.
    /// </summary>
    /// <remarks>
    /// Off by default, which is a stopped surface still showing a picture. A
    /// stop rewinds, so what stays on screen is the start of the clip rather
    /// than the frame playback ended on. Pausing is unaffected either way.
    /// </remarks>
    public void SetPosterWhenStopped(bool posterWhenStopped) =>
        Command(
            NativeMethods.acacia_video_set_poster_when_stopped(Id, posterWhenStopped ? (byte)1 : (byte)0),
            "Video set poster when stopped failed"
        );

    /// <summary>
    /// Show <paramref name="path"/> whenever this surface has no picture --
    /// while a source loads, before one is named, and after a stop that asks
    /// for it. Pass <see langword="null"/> or an empty path to show whatever
    /// the element's own style says.
    /// </summary>
    /// <remarks>
    /// The path names an image the way a CSS <c>background-image</c> does, and
    /// is drawn the way one is: a fit applies to the picture and not to the
    /// poster, which fills the box.
    /// </remarks>
    public void SetPoster(string? path) =>
        SetPoster(
            path,
            static (id, ptr, length) => NativeMethods.acacia_video_set_poster(id, ptr, length),
            "Video set poster failed"
        );

    /// <summary>
    /// Show <paramref name="path"/> instead when this surface's source failed.
    /// Unset, a failure shows the ordinary poster.
    /// </summary>
    public void SetErrorPoster(string? path) =>
        SetPoster(
            path,
            static (id, ptr, length) => NativeMethods.acacia_video_set_error_poster(id, ptr, length),
            "Video set error poster failed"
        );

    private unsafe void SetPoster(string? path, Func<ulong, nint, int, StatusCode> native, string message)
    {
        if (string.IsNullOrEmpty(path))
        {
            Command(native(Id, 0, 0), message);
            return;
        }

        int byteCount = RuntimeReferenceGuards.StrictUtf8.GetByteCount(path);
        Span<byte> bytes = byteCount <= StackSourceBytes ? stackalloc byte[byteCount] : new byte[byteCount];
        RuntimeReferenceGuards.StrictUtf8.GetBytes(path, bytes);

        fixed (byte* ptr = bytes)
            Command(native(Id, (nint)ptr, bytes.Length), message);
    }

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
        Span<byte> bytes = byteCount <= StackSourceBytes ? stackalloc byte[byteCount] : new byte[byteCount];
        RuntimeReferenceGuards.StrictUtf8.GetBytes(src, bytes);

        fixed (byte* ptr = bytes)
            Command(NativeMethods.acacia_video_set_source(Id, (nint)ptr, bytes.Length), "Video set source failed");
    }

    /// <summary>
    /// Show nothing here, whatever the markup says. The surface stays
    /// addressable and keeps its history, so it can be given another source.
    /// </summary>
    public void ClearSource() => Command(NativeMethods.acacia_video_clear_source(Id), "Video clear source failed");

    private unsafe bool TryReadSnapshot(out VideoSnapshot snapshot, out StatusCode status)
    {
        FfiVideoSnapshot native;
        status = NativeMethods.acacia_video_read_snapshot(VideoAbi.Version, Id, (nint)(&native));
        if (status != StatusCode.Ok)
        {
            snapshot = default;
            return false;
        }

        VideoSnapshot.ValidateNative(native);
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
            ReadMessage()
        );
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
        return required <= 1 ? string.Empty : RuntimeReferenceGuards.StrictUtf8.GetString(heap.AsSpan(0, required - 1));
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
