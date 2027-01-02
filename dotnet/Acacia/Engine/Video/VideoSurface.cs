using System.Runtime.CompilerServices;
using Acacia.Engine.Audio;
using Acacia.Engine.Serialization;
using Acacia.Engine.UI;
#nullable enable

namespace Acacia.Engine.Video;

/// <summary>Names one video surface: a canvas and the element on it.</summary>
/// <remarks>
/// A digest of the surface's identity rather than its position, so it survives
/// a document reorder and a hot reload, and the same surface answers to the
/// same value on the next run. Reach the one a <c>&lt;video&gt;</c> element
/// presents with <see cref="Of"/> and compare it against the surface an event
/// carries.
/// </remarks>
public readonly partial struct VideoSurface : IEquatable<VideoSurface>
{
    private VideoSurface(ulong value) => Value = value;

    /// <summary>Names no surface. This is what a default value is.</summary>
    public static VideoSurface None => default;

    /// <summary>The value a script stores.</summary>
    public ulong Value { get; }

    /// <summary>Whether this names no surface.</summary>
    public bool IsNone => Value == 0;

    /// <summary>The handle a stored <see cref="Value"/> names.</summary>
    /// <remarks>A value that names nothing simply resolves to no surface.</remarks>
    public static VideoSurface FromRaw(ulong value) => new(value);

    /// <summary>The surface <paramref name="element"/> presents.</summary>
    /// <remarks>
    /// The element is the one the script already holds from its document;
    /// video adapts it to its playback controls.
    /// </remarks>
    /// <exception cref="VideoSurfaceException">
    /// The element presents no video surface: it is not a <c>&lt;video&gt;</c>
    /// element, or the video system has not run since it was mounted.
    /// </exception>
    public static unsafe VideoSurface Of(Element element)
    {
        ArgumentNullException.ThrowIfNull(element);

        ulong surface;
        StatusCode status = NativeMethods.acacia_video_surface_of(element.Entity, (nint)(&surface));
        VideoSurfaceException.ThrowIfFailed(status, "Video surface lookup failed");
        return new VideoSurface(surface);
    }

    public bool Equals(VideoSurface other) => Value == other.Value;

    public override bool Equals(object? obj) => obj is VideoSurface other && Equals(other);

    public override int GetHashCode() => Value.GetHashCode();

    public override string ToString() => $"VideoSurface({Value:X16})";

    public static bool operator ==(VideoSurface left, VideoSurface right) => left.Equals(right);

    public static bool operator !=(VideoSurface left, VideoSurface right) => !left.Equals(right);

    /// <summary>
    /// Read everything about this surface at one instant.
    /// </summary>
    /// <exception cref="VideoSurfaceException">
    /// The document holds no surface this names. An element removed from its
    /// document takes its surface with it, so a handle held
    /// past removal throws here.
    /// </exception>
    public unsafe VideoSnapshot GetSnapshot()
    {
        FfiVideoSnapshot native;
        StatusCode status = NativeMethods.acacia_video_read_snapshot(VideoAbi.Version, Value, (nint)(&native));
        VideoSurfaceException.ThrowIfFailed(status, "Video snapshot failed");
        VideoSnapshot.ValidateNative(native);
        return new VideoSnapshot(native, ReadError(native));
    }

    /// <summary>Play, restarting from zero when the clip had reached its end.</summary>
    public void Play() => Command(NativeMethods.acacia_video_play(Value), "Video play failed");

    /// <summary>Hold on the frame being shown.</summary>
    public void Pause() => Command(NativeMethods.acacia_video_pause(Value), "Video pause failed");

    /// <summary>Stop and reset the position to zero.</summary>
    public void Stop() => Command(NativeMethods.acacia_video_stop(Value), "Video stop failed");

    /// <summary>
    /// Ask to move to <paramref name="seconds"/>. The move lands on the next
    /// update, and successive asks before then collapse to the last one.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">The position is not finite.</exception>
    public void Seek(double seconds)
    {
        RuntimeReferenceGuards.RequireFinite(seconds, nameof(seconds));
        Command(NativeMethods.acacia_video_seek(Value, seconds), "Video seek failed");
    }

    /// <summary>Set whether the clip restarts when it reaches the end.</summary>
    public void SetLooping(bool looping) =>
        Command(NativeMethods.acacia_video_set_looping(Value, looping ? (byte)1 : (byte)0), "Video set looping failed");

    /// <summary>Set the rate the clip plays at. Zero holds the picture.</summary>
    /// <exception cref="ArgumentOutOfRangeException">The rate is negative or not finite.</exception>
    public void SetSpeed(float speed)
    {
        RuntimeReferenceGuards.RequireNonNegative(speed, nameof(speed));
        Command(NativeMethods.acacia_video_set_speed(Value, speed), "Video set speed failed");
    }

    /// <summary>
    /// Set the linear gain, where one is the clip as authored. Not capped
    /// there; negative and non-finite values are refused.
    /// </summary>
    /// <remarks>
    /// This and the four below belong to the surface rather than to the clip on
    /// it, so unlike the transport they apply to a surface with no clip and
    /// survive a source change. They reach the mixer on the next update.
    /// </remarks>
    /// <exception cref="ArgumentOutOfRangeException">The gain is negative or not finite.</exception>
    public void SetVolume(float volume)
    {
        RuntimeReferenceGuards.RequireNonNegative(volume, nameof(volume));
        Command(NativeMethods.acacia_video_set_volume(Value, volume), "Video set volume failed");
    }

    /// <summary>
    /// Silence the surface without giving up its mixer voice, so the clock it
    /// follows keeps running and unmuting does not have to find the picture
    /// again. <see cref="SetAudioEnabled"/> is the one that releases the voice.
    /// </summary>
    public void SetMuted(bool muted) =>
        Command(NativeMethods.acacia_video_set_muted(Value, muted ? (byte)1 : (byte)0), "Video set muted failed");

    /// <summary>
    /// Set whether the surface routes audio to the mixer at all. Switching it
    /// off releases the voice, and playback then follows engine time.
    /// </summary>
    public void SetAudioEnabled(bool enabled) =>
        Command(
            NativeMethods.acacia_video_set_audio_enabled(Value, enabled ? (byte)1 : (byte)0),
            "Video set audio enabled failed"
        );

    /// <summary>
    /// Set the mixer bus the voice plays on. A bus is chosen when a voice
    /// starts, so this restarts a running one.
    /// </summary>
    public void SetAudioBus(AudioBusId bus) =>
        Command(NativeMethods.acacia_video_set_audio_bus(Value, bus.Value), "Video set audio bus failed");

    /// <summary>
    /// Set what the voice is worth when the mixer runs out of them. Restarts a
    /// running voice the way the bus does.
    /// </summary>
    public void SetAudioPriority(AudioPriority priority) =>
        Command(
            NativeMethods.acacia_video_set_audio_priority(Value, priority.Value),
            "Video set audio priority failed"
        );

    /// <summary>
    /// Play <paramref name="clip"/> here instead of the source the element's
    /// markup names.
    /// </summary>
    /// <remarks>
    /// The clip opens on the next update -- the same boundary a markup change is
    /// honoured on -- and the request holds until the markup names a different
    /// source, at which point the document wins again.
    /// </remarks>
    /// <exception cref="ArgumentException"><paramref name="clip"/> names no clip.</exception>
    public unsafe void SetSource(AssetRef<VideoClipAsset> clip)
    {
        if (clip.IsEmpty)
            throw new ArgumentException("Video clip reference must not be empty.", nameof(clip));

        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(clip.Id.Value, new Span<byte>(idBytes, 16));
        Command(NativeMethods.acacia_video_set_source(Value, (nint)idBytes), "Video set source failed");
    }

    /// <summary>
    /// Show nothing here, whatever the markup says. The surface stays
    /// addressable and keeps its history, so it can be given another source.
    /// </summary>
    public void ClearSource() => Command(NativeMethods.acacia_video_clear_source(Value), "Video clear source failed");

    private static VideoPlaybackError? ReadError(in FfiVideoSnapshot native)
    {
        if (native.HasError == 0)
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
    /// snapshot already says why it is not playing. Only a handle the document
    /// answers nothing for is a failure.
    /// </summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static void Command(StatusCode status, string message) =>
        VideoSurfaceException.ThrowIfFailed(status, message);

    /// Long enough for the paths and decoder messages that make up nearly every
    /// failure text.
    private const int MessageBufferSize = 512;
}
