namespace Acacia.Engine;

public static partial class AudioMixer
{
    /// <summary>Record post-fader bus PCM into a bounded take.</summary>
    public static unsafe AudioRecording StartRecording(AudioBusId bus, AudioRecordingOptions? options = null)
    {
        AudioRecordingOptions resolved = options ?? new AudioRecordingOptions();
        resolved.Validate();
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_mixer_start_recording(bus.Value, resolved.MaxFrames, (IntPtr)(&handle)),
            "Bus recording failed"
        );
        return new AudioRecording(handle);
    }
}
