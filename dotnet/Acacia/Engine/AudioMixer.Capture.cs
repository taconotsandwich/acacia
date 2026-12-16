namespace Acacia.Engine;

public static unsafe partial class AudioMixer
{
    /// <summary>
    /// Pause or resume an open file. Paused blocks are omitted; resuming continues the same file without inserting
    /// silence.
    /// </summary>
    public static void SetCapturePaused(AudioBusId bus, bool paused) =>
        AudioInterop.Check(
            NativeMethods.acacia_audio_mixer_set_capture_paused(bus.Value, paused ? (byte)1 : (byte)0),
            "Audio capture pause failed"
        );

    /// <summary>
    /// Write the bus's post-fader output to a WAV file at <paramref name="path"/>, at the output's rate and channel
    /// count,
    /// until <see cref="StopCapture"/>. The file is created here; a capture already running on the bus is closed first.
    /// A
    /// build with the <c>audio_wav</c> knob off throws.
    /// </summary>
    public static void StartCapture(AudioBusId bus, string path, AudioCaptureOptions options)
    {
        EnumGuards.ThrowIfUndefined(options.Format, $"{nameof(options)}.{nameof(AudioCaptureOptions.Format)}");
        if (options.BufferMs == 0)
            throw new ArgumentOutOfRangeException(
                $"{nameof(options)}.{nameof(AudioCaptureOptions.BufferMs)}",
                options.BufferMs,
                "BufferMs must be longer than zero."
            );
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(path, nameof(path));
        fixed (byte* data = bytes)
        {
            AudioInterop.Check(
                NativeMethods.acacia_audio_mixer_start_capture(
                    bus.Value,
                    (IntPtr)data,
                    bytes.Length,
                    (byte)options.Format,
                    options.BufferMs
                ),
                "Audio capture start failed"
            );
        }
    }

    /// <summary>
    /// Close the bus's file and report where the capture ended, or null when no capture runs on the bus.
    /// </summary>
    public static AudioCaptureStatus? StopCapture(AudioBusId bus)
    {
        FfiAudioCaptureStatus value;
        int status = NativeMethods.acacia_audio_mixer_stop_capture(bus.Value, (IntPtr)(&value));
        if (status < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Audio capture stop failed"));
        if (status == 0)
            return null;
        // The mixer no longer holds the capture, so its error comes back through the last error.
        string? error = value.HasError != 0 ? NativeErrors.TakeLastError() ?? string.Empty : null;
        return new AudioCaptureStatus(value.Frames, value.DroppedFrames, value.Paused != 0, value.Finished != 0, error);
    }

    /// <summary>Whether a capture runs on the bus.</summary>
    public static bool IsCaptureRunning(AudioBusId bus) =>
        AudioInterop.ReadBool(
            NativeMethods.acacia_audio_mixer_is_capture_running(bus.Value),
            "Audio capture state read failed"
        );

    /// <summary>
    /// Where the bus's capture stands, or null without one. A capture whose writer failed stays until stopped, with its
    /// error set.
    /// </summary>
    public static AudioCaptureStatus? CaptureStatus(AudioBusId bus)
    {
        FfiAudioCaptureStatus value;
        int status = NativeMethods.acacia_audio_mixer_get_capture_status(bus.Value, (IntPtr)(&value));
        if (status < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Audio capture status read failed"));
        if (status == 0)
            return null;
        string? error =
            value.HasError != 0
                ? AudioInterop.ReadText(bus.Value, NativeMethods.acacia_audio_mixer_get_capture_error)
                : null;
        return new AudioCaptureStatus(value.Frames, value.DroppedFrames, value.Paused != 0, value.Finished != 0, error);
    }
}
