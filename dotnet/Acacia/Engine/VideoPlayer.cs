#nullable enable

namespace Acacia.Engine;

/// <summary>Backed presentation modes for an in-world <see cref="VideoPlayer"/>.</summary>
public enum VideoRenderMode : byte
{
    /// <summary>Bind the frame to the entity's mesh material base color.</summary>
    MaterialOverride = 0,

    /// <summary>Decode and publish <see cref="VideoPlayer.Texture"/> without binding it automatically.</summary>
    ApiOnly = 1,

    /// <summary>Present the frame fullscreen over the rendered world through the camera-near-plane cutscene pass.</summary>
    CameraNearPlane = 2,
}

/// <summary>Transport state of an in-world <see cref="VideoPlayer"/>.</summary>
public enum VideoPlaybackState : byte
{
    Stopped = 0,
    Playing = 1,
    Paused = 2,
}

/// <summary>
/// Plays a video clip through an explicit render mode. The player exposes the
/// decoded runtime texture, transport controls, exact time/frame seek, and clip
/// metadata backed by the native video runtime.
/// </summary>
public sealed class VideoPlayer : Component3D
{
    internal VideoPlayer(EntityRef entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity.Inner);
    }

    /// <summary>Whether a clip is currently assigned to this player.</summary>
    public bool HasClip => ReadData().HasClip != 0;

    /// <summary>Whether the assigned clip is decoded and ready to present.</summary>
    public bool IsPrepared => ReadData().IsPrepared != 0;

    /// <summary>Whether playback restarts from the beginning when it reaches the end.</summary>
    public bool IsLooping
    {
        get => ReadData().Looping != 0;
        set
        {
            FfiVideoPlayer data = ReadData();
            data.Looping = value ? (byte)1 : (byte)0;
            WriteData(in data);
        }
    }

    /// <summary>Playback speed multiplier. Must be finite and non-negative.</summary>
    public float PlaybackSpeed
    {
        get => ReadData().Speed;
        set
        {
            if (!float.IsFinite(value) || value < 0f)
                throw new ArgumentOutOfRangeException(nameof(value), value, "PlaybackSpeed must be finite and non-negative.");

            FfiVideoPlayer data = ReadData();
            data.Speed = value;
            WriteData(in data);
        }
    }

    /// <summary>How this player presents frames.</summary>
    public VideoRenderMode RenderMode
    {
        get => (VideoRenderMode)ReadData().RenderMode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            FfiVideoPlayer data = ReadData();
            data.RenderMode = (byte)value;
            WriteData(in data);
        }
    }

    /// <summary>
    /// Runtime texture backing the current frame, or null when none. Assign it
    /// to a material runtime texture slot to present the video on an arbitrary
    /// surface.
    /// </summary>
    public Texture2D? Texture
    {
        get
        {
            ulong handle = ReadData().Texture;
            return handle == 0 ? null : Texture2D.WrapBorrowed(handle);
        }
    }

    /// <summary>Current transport state.</summary>
    public VideoPlaybackState State => (VideoPlaybackState)ReadData().State;

    /// <summary>Whether the player is currently playing.</summary>
    public bool IsPlaying => State == VideoPlaybackState.Playing;

    /// <summary>Whether playback is paused.</summary>
    public bool IsPaused => State == VideoPlaybackState.Paused;

    /// <summary>Whether playback is stopped.</summary>
    public bool IsStopped => State == VideoPlaybackState.Stopped;

    /// <summary>Current playback time in seconds.</summary>
    public double Time
    {
        get => ReadData().Time;
        set => Seek(value);
    }

    /// <summary>Length of the assigned clip in seconds, or 0 when none is prepared.</summary>
    public double Length => ReadData().Length;

    /// <summary>Playback position as a fraction in 0..1.</summary>
    public double Progress
    {
        get
        {
            FfiVideoPlayer data = ReadData();
            return data.Length > 0.0 ? Math.Clamp(data.Time / data.Length, 0.0, 1.0) : 0.0;
        }
    }

    /// <summary>Current decoded frame index.</summary>
    public uint Frame
    {
        get => ReadData().Frame;
        set => SeekFrame(value);
    }

    /// <summary>Total decoded frame count of the assigned clip, or 0 when none is prepared.</summary>
    public uint FrameCount => ReadData().FrameCount;

    /// <summary>Nominal frame rate of the assigned clip in frames per second.</summary>
    public float FrameRate => ReadData().FrameRate;

    /// <summary>Width in pixels of the assigned clip, or 0 when none is prepared.</summary>
    public uint Width => ReadData().Width;

    /// <summary>Height in pixels of the assigned clip, or 0 when none is prepared.</summary>
    public uint Height => ReadData().Height;

    /// <summary>Assign the clip this player presents.</summary>
    public void SetClip(VideoClipAsset clip)
    {
        ArgumentNullException.ThrowIfNull(clip);
        if (clip.Handle == 0)
            throw new InvalidOperationException("Video clip asset has no loaded handle.");

        StatusCode status = NativeMethods.acacia_video_player_set_clip(Entity.Inner, clip.Handle);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Video player clip assignment failed", status));
    }

    /// <summary>Clear the assigned clip; the player stops presenting.</summary>
    public void ClearClip()
    {
        StatusCode status = NativeMethods.acacia_video_player_clear_clip(Entity.Inner);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Video player clip clear failed", status));
    }

    /// <summary>Start or resume playback.</summary>
    public void Play() => SetDesiredState(VideoPlaybackState.Playing);

    /// <summary>Pause playback, holding the current frame.</summary>
    public void Pause() => SetDesiredState(VideoPlaybackState.Paused);

    /// <summary>Stop playback and rewind to the first frame.</summary>
    public void Stop() => SetDesiredState(VideoPlaybackState.Stopped);

    /// <summary>Seek to the given playback time in seconds.</summary>
    public void Seek(double seconds)
    {
        if (!double.IsFinite(seconds))
            throw new ArgumentOutOfRangeException(nameof(seconds), seconds, "seconds must be finite.");

        StatusCode status = NativeMethods.acacia_video_player_seek(Entity.Inner, seconds);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Video player seek failed", status));
    }

    /// <summary>Seek to the given decoded frame index.</summary>
    public void SeekFrame(uint frame)
    {
        StatusCode status = NativeMethods.acacia_video_player_seek_frame(Entity.Inner, frame);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Video player frame seek failed", status));
    }

    /// <summary>Advance to the next decoded frame on the next video update.</summary>
    public void StepForward() => SeekFrame(Frame + 1);

    private void SetDesiredState(VideoPlaybackState state)
    {
        FfiVideoPlayer data = ReadData();
        data.DesiredState = (byte)state;
        WriteData(in data);
    }

    private unsafe FfiVideoPlayer ReadData()
    {
        FfiVideoPlayer data;
        StatusCode status = NativeMethods.acacia_video_player_get(Entity.Inner, (nint)(&data));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Video player read failed", status));
        return data;
    }

    private unsafe void WriteData(in FfiVideoPlayer data)
    {
        FfiVideoPlayer mutable = data;
        StatusCode status = NativeMethods.acacia_video_player_set(Entity.Inner, (nint)(&mutable));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Video player write failed", status));
    }
}
