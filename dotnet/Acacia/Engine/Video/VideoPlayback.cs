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
    internal static void ValidateNative(in FfiVideoSnapshot native)
    {
        VideoAbi.Validate(native.AbiVersion, nameof(FfiVideoSnapshot));
        EnumGuards.ThrowIfUndefined(native.Readiness, nameof(Readiness));
        EnumGuards.ThrowIfUndefined(native.State, nameof(State));
        EnumGuards.ThrowIfUndefined(native.Backend, nameof(Backend));
        EnumGuards.ThrowIfUndefined(native.Fit, nameof(Fit));
    }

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
        AudioUnderrunFrames = native.AudioUnderrunFrames;
        Volume = native.AudioVolume;
        IsMuted = native.AudioMuted != 0;
        AudioEnabled = native.AudioEnabled != 0;
        AudioBus = native.AudioBus;
        AudioPriority = native.AudioPriority;
        Width = native.Width;
        Height = native.Height;
        Backend = native.Backend;
        Fit = native.Fit;
        AlignmentX = native.AlignX;
        AlignmentY = native.AlignY;
        PosterWhenStopped = native.PosterWhenStopped != 0;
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

    public ulong AudioUnderrunFrames { get; }

    /// <summary>
    /// Linear gain, where one is the clip as authored. Belongs to the surface
    /// rather than to the clip on it, so it reads the same across a source
    /// change and is answerable before any source has loaded.
    /// </summary>
    public float Volume { get; }

    /// <summary>Whether the surface is silenced while still holding its voice.</summary>
    public bool IsMuted { get; }

    /// <summary>Whether the surface routes audio to the mixer at all.</summary>
    public bool AudioEnabled { get; }

    /// <summary>The mixer bus the voice plays on; zero is the master bus.</summary>
    public uint AudioBus { get; }

    /// <summary>What the voice is worth when the mixer runs out of them.</summary>
    public byte AudioPriority { get; }

    public uint Width { get; }

    public uint Height { get; }

    /// <summary>
    /// The backend decoding this surface, chosen per device rather than per
    /// build. <see cref="VideoBackend.Unknown"/> when nothing is loaded.
    /// </summary>
    public VideoBackend Backend { get; }

    /// <summary>
    /// How the picture is scaled into the box the layout gave it. Belongs to
    /// the surface rather than to the clip, so it reads the same across a
    /// source change.
    /// </summary>
    public VideoFit Fit { get; }

    /// <summary>
    /// Where the picture sits horizontally when the fit leaves slack, from zero
    /// at the left edge to one at the right.
    /// </summary>
    public float AlignmentX { get; }

    /// <summary>
    /// Where the picture sits vertically when the fit leaves slack, from zero
    /// at the top edge to one at the bottom.
    /// </summary>
    public float AlignmentY { get; }

    /// <summary>
    /// Whether stopping returns the surface to its poster rather than leaving a
    /// picture on it.
    /// </summary>
    public bool PosterWhenStopped { get; }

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
        Command(
            NativeMethods.acacia_video_set_muted(Id, muted ? (byte)1 : (byte)0),
            "Video set muted failed");

    /// <summary>
    /// Set whether the surface routes audio to the mixer at all. Switching it
    /// off releases the voice, and playback then follows engine time.
    /// </summary>
    public void SetAudioEnabled(bool enabled) =>
        Command(
            NativeMethods.acacia_video_set_audio_enabled(Id, enabled ? (byte)1 : (byte)0),
            "Video set audio enabled failed");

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
        Command(
            NativeMethods.acacia_video_set_audio_priority(Id, priority),
            "Video set audio priority failed");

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
            NativeMethods.acacia_video_set_poster_when_stopped(
                Id,
                posterWhenStopped ? (byte)1 : (byte)0),
            "Video set poster when stopped failed");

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
            "Video set poster failed");

    /// <summary>
    /// Show <paramref name="path"/> instead when this surface's source failed.
    /// Unset, a failure shows the ordinary poster.
    /// </summary>
    public void SetErrorPoster(string? path) =>
        SetPoster(
            path,
            static (id, ptr, length) => NativeMethods.acacia_video_set_error_poster(id, ptr, length),
            "Video set error poster failed");

    private unsafe void SetPoster(
        string? path,
        Func<ulong, nint, int, StatusCode> native,
        string message)
    {
        if (string.IsNullOrEmpty(path))
        {
            Command(native(Id, 0, 0), message);
            return;
        }

        int byteCount = RuntimeReferenceGuards.StrictUtf8.GetByteCount(path);
        Span<byte> bytes = byteCount <= StackSourceBytes
            ? stackalloc byte[byteCount]
            : new byte[byteCount];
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
