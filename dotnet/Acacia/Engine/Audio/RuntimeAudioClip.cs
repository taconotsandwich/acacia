namespace Acacia.Engine.Audio;

/// <summary>
/// An audio clip a script made, from samples, from a formula or from another
/// clip. It lives until it is disposed or collected; a voice that plays it
/// keeps the samples it needs.
/// </summary>
public sealed class RuntimeAudioClip : IDisposable
{
    private readonly AssetHandle<AudioClipAsset> _handle;

    private RuntimeAudioClip(AssetHandle<AudioClipAsset> handle) => _handle = handle;

    /// <summary>The clip to play, analyze or give to a source.</summary>
    /// <exception cref="ObjectDisposedException">The clip is disposed.</exception>
    public AudioClipAsset Asset => _handle.Asset;

    /// <summary>Copies complete interleaved frames into a clip.</summary>
    /// <param name="samples">The samples, <paramref name="channels"/> for each frame.</param>
    /// <param name="sampleRate">Frames a second.</param>
    /// <param name="channels">Channels, 1 to 64.</param>
    public static unsafe RuntimeAudioClip Buffered(
        ReadOnlySpan<float> samples,
        int sampleRate = 48_000,
        int channels = 2
    )
    {
        AudioGuards.RequireParameter(
            sampleRate > 0
                && channels > 0
                && channels <= AudioSpeakerLayout.MaxChannels
                && samples.Length % channels == 0,
            "buffered clip",
            "buffered audio requires a positive sample rate, 1..=64 channels, and whole frames"
        );
        byte* id = stackalloc byte[16];
        ulong handle;
        fixed (float* data = samples)
            AudioInterop.Check(
                NativeMethods.acacia_audio_clip_buffered(
                    (IntPtr)data,
                    (uint)samples.Length,
                    (uint)sampleRate,
                    (ushort)channels,
                    (IntPtr)id,
                    (IntPtr)(&handle)
                ),
                "Buffered audio clip creation failed"
            );
        return FromNative(id, handle);
    }

    /// <summary>A mono tone made from a formula, peaking at 0.5.</summary>
    /// <param name="waveform">The shape of the tone.</param>
    /// <param name="hz">Its frequency; noise ignores it.</param>
    /// <param name="seconds">Its length.</param>
    /// <param name="sampleRate">Frames a second.</param>
    public static unsafe RuntimeAudioClip Generated(
        AudioWaveform waveform,
        double hz,
        double seconds,
        int sampleRate = 48_000
    )
    {
        EnumGuards.ThrowIfUndefined(waveform, nameof(waveform));
        AudioGuards.RequireParameter(
            double.IsFinite(hz) && hz >= 0 && double.IsFinite(seconds) && seconds >= 0,
            "generated clip",
            "generated audio frequency and duration must be finite and nonnegative"
        );
        AudioGuards.RequireParameter(
            sampleRate > 0,
            "generated clip",
            "generated audio sample rate must fit a positive signed integer"
        );
        byte* id = stackalloc byte[16];
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_clip_generated(
                (byte)waveform,
                hz,
                seconds,
                (uint)sampleRate,
                (IntPtr)id,
                (IntPtr)(&handle)
            ),
            "Audio clip generation failed"
        );
        return FromNative(id, handle);
    }

    public void Dispose() => _handle.Dispose();

    internal static unsafe RuntimeAudioClip FromNative(byte* id, ulong handle) =>
        new(AudioClipAsset.FromNative(id, handle));
}
