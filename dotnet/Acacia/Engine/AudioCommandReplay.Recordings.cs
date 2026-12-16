namespace Acacia.Engine;

internal sealed unsafe partial class AudioCommandReplay
{
    public AudioPcmFormat? PcmFormat(ulong analyzer)
    {
        FfiAudioPcmFormat value;
        return HasValue(
            NativeMethods.acacia_audio_command_replay_get_pcm_format(RequireHandle(), analyzer, (IntPtr)(&value))
        )
            ? new AudioPcmFormat(value.SampleRate, value.Channels)
            : null;
    }

    public AudioPcmStatus? PcmStatus(ulong analyzer)
    {
        FfiAudioPcmStatus value;
        return HasValue(
            NativeMethods.acacia_audio_command_replay_get_pcm_status(RequireHandle(), analyzer, (IntPtr)(&value))
        )
            ? new AudioPcmStatus(value.AvailableFrames, value.DroppedFrames, value.Finished != 0)
            : null;
    }

    public AudioPcmRead ReadPcm(ulong analyzer, Span<float> destination)
    {
        ulong handle = RequireHandle();
        FfiAudioPcmRead read;
        fixed (float* samples = destination)
        {
            AudioInterop.Check(
                NativeMethods.acacia_audio_command_replay_read_pcm(
                    handle,
                    analyzer,
                    (IntPtr)samples,
                    (uint)destination.Length,
                    (IntPtr)(&read)
                ),
                "Replay PCM read failed"
            );
        }
        return AudioPcmRead.FromNative(read);
    }

    public AudioRecordingStatus? RecordingStatus(ulong analyzer)
    {
        FfiAudioRecordingStatus value;
        return HasValue(
            NativeMethods.acacia_audio_command_replay_get_recording_status(RequireHandle(), analyzer, (IntPtr)(&value))
        )
            ? AudioRecordingStatus.FromNative(value)
            : null;
    }

    public AudioRecordedClip TakeRecording(ulong analyzer)
    {
        byte* id = stackalloc byte[16];
        ulong handle;
        FfiAudioRecordingStatus status;
        AudioInterop.Check(
            NativeMethods.acacia_audio_command_replay_take_recording(
                RequireHandle(),
                analyzer,
                (IntPtr)id,
                (IntPtr)(&handle),
                (IntPtr)(&status)
            ),
            "Replay recording export failed"
        );
        return new(AudioClipAsset.FromNative(id, handle), AudioRecordingStatus.FromNative(status));
    }

    public AudioCaptureStatus ExportCapture(ulong analyzer, string path)
    {
        ulong handle = RequireHandle();
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(path, nameof(path));
        FfiAudioCaptureStatus status;
        fixed (byte* data = bytes)
        {
            AudioInterop.Check(
                NativeMethods.acacia_audio_command_replay_export_capture(
                    handle,
                    analyzer,
                    (IntPtr)data,
                    bytes.Length,
                    (IntPtr)(&status)
                ),
                "Replay file export failed"
            );
        }
        return new(
            status.Frames,
            status.DroppedFrames,
            status.Paused != 0,
            status.Finished != 0,
            status.HasError != 0 ? NativeErrors.Describe("Replay file export failed") : null
        );
    }
}
