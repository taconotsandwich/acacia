namespace Acacia.Engine.Audio;

public static partial class Audio
{
    public static unsafe AudioPcmStream PlayPcmStream(AudioPcmStreamOptions? options = null)
    {
        AudioPcmStreamOptions resolved = options ?? new AudioPcmStreamOptions();
        FfiAudioPcmStreamOptions native = resolved.ToNative();
        using var concurrency = new AudioConcurrencyPins(resolved.Concurrency);
        using var ambisonic = new AudioAmbisonicPins(resolved.Ambisonic);
        ulong handle;
        uint voice;
        AudioInterop.Check(
            NativeMethods.acacia_audio_pcm_stream_open(
                (IntPtr)(&native),
                concurrency.Pointer,
                ambisonic.Pointer,
                (IntPtr)(&handle),
                (IntPtr)(&voice)
            ),
            "PCM stream creation failed"
        );
        return new AudioPcmStream(handle, voice, resolved);
    }
}
