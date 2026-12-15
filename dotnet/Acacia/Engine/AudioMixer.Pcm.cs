namespace Acacia.Engine;

public static partial class AudioMixer
{
    /// <summary>Subscribe to post-fader bus PCM. The master tap precedes the global master-volume control.</summary>
    public static unsafe AudioPcmSubscription SubscribePcm(AudioBusId bus, AudioPcmOptions? options = null)
    {
        AudioPcmOptions resolved = options ?? new AudioPcmOptions();
        resolved.Validate();
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_mixer_subscribe_pcm(bus.Value, resolved.CapacityFrames, (IntPtr)(&handle)),
            "PCM subscription failed"
        );
        return new AudioPcmSubscription(handle);
    }
}
