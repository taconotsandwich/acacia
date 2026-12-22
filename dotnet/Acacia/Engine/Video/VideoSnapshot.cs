#nullable enable
using Acacia.Engine.Audio;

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
        AudioBus = new AudioBusId(native.AudioBus);
        AudioPriority = new AudioPriority(native.AudioPriority);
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

    /// <summary>The mixer bus the voice plays on.</summary>
    public AudioBusId AudioBus { get; }

    /// <summary>What the voice is worth when the mixer runs out of them.</summary>
    public AudioPriority AudioPriority { get; }

    public uint Width { get; }

    public uint Height { get; }

    /// <summary>
    /// The backend decoding this surface, chosen per device rather than per
    /// build. <see cref="VideoBackend.Unknown"/> when nothing is loaded.
    /// </summary>
    internal VideoBackend Backend { get; }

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
