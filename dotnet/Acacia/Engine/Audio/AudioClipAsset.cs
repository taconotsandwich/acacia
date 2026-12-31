using Acacia.Engine.Serialization;

namespace Acacia.Engine.Audio;

public sealed partial class AudioClipAsset
{
    /// <summary>Clip length in sample frames.</summary>
    public unsafe ulong Frames
    {
        get
        {
            ulong frames;
            AudioInterop.Check(
                NativeMethods.acacia_audio_clip_get_frames(Handle, (IntPtr)(&frames)),
                "Audio clip length read failed"
            );
            return frames;
        }
    }

    public unsafe ulong SampleBytes
    {
        get
        {
            ulong bytes;
            AudioInterop.Check(
                NativeMethods.acacia_audio_clip_sample_bytes(Handle, (IntPtr)(&bytes)),
                "Audio clip sample size read failed"
            );
            return bytes;
        }
    }

    public unsafe AudioAmbisonicFormat? AmbisonicFormat
    {
        get
        {
            byte format,
                present;
            AudioInterop.Check(
                NativeMethods.acacia_audio_clip_get_ambisonic_format(Handle, (IntPtr)(&format), (IntPtr)(&present)),
                "Audio soundfield format read failed"
            );
            return present == 0 ? null : (AudioAmbisonicFormat)format;
        }
    }

    public unsafe AssetHandle<AudioClipAsset> WithAmbisonicFormat(AudioAmbisonicFormat? format)
    {
        if (format is { } value)
            EnumGuards.ThrowIfUndefined(value, nameof(format));
        byte* id = stackalloc byte[16];
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_clip_with_ambisonic_format(
                Handle,
                format is { } selected ? (int)selected : -1,
                (IntPtr)id,
                (IntPtr)(&handle)
            ),
            "Audio soundfield format assignment failed"
        );
        return FromNative(id, handle);
    }

    public static unsafe AssetHandle<AudioClipAsset> Buffered(
        ReadOnlySpan<float> samples,
        uint sampleRate = 48_000,
        ushort channels = 2
    )
    {
        ArgumentOutOfRangeException.ThrowIfZero(sampleRate);
        if (channels is 0 or > 64)
            throw new ArgumentOutOfRangeException(nameof(channels));
        if (samples.Length % channels != 0)
            throw new ArgumentException("PCM must contain complete interleaved frames.", nameof(samples));
        byte* id = stackalloc byte[16];
        ulong handle;
        fixed (float* data = samples)
            AudioInterop.Check(
                NativeMethods.acacia_audio_clip_buffered(
                    (IntPtr)data,
                    (uint)samples.Length,
                    sampleRate,
                    channels,
                    (IntPtr)id,
                    (IntPtr)(&handle)
                ),
                "Buffered audio clip creation failed"
            );
        return FromNative(id, handle);
    }

    public unsafe AudioSpeakerLayout SpeakerLayout
    {
        get
        {
            FfiAudioSpeakerLayout layout;
            AudioInterop.Check(
                NativeMethods.acacia_audio_clip_get_speaker_layout(Handle, (IntPtr)(&layout)),
                "Audio clip layout read failed"
            );
            return AudioSpeakerLayout.FromNative(layout);
        }
    }

    public unsafe AssetHandle<AudioClipAsset> WithSpeakerLayout(AudioSpeakerLayout layout)
    {
        ArgumentNullException.ThrowIfNull(layout);
        FfiAudioSpeakerLayout value = layout.ToNative();
        byte* id = stackalloc byte[16];
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_clip_with_speaker_layout(
                Handle,
                (IntPtr)(&value),
                (IntPtr)id,
                (IntPtr)(&handle)
            ),
            "Audio clip layout assignment failed"
        );
        return FromNative(id, handle);
    }

    public unsafe AudioCue[] Cues
    {
        get
        {
            int count = NativeMethods.acacia_audio_clip_get_cue_count(Handle);
            if (count < 0)
                throw AudioException.Failure("Audio cue count read failed");
            var cues = new AudioCue[count];
            for (uint index = 0; index < count; index++)
            {
                FfiAudioCue cue;
                AudioInterop.Check(
                    NativeMethods.acacia_audio_clip_get_cue(Handle, index, (IntPtr)(&cue)),
                    "Audio cue read failed"
                );
                string label = AudioInterop.ReadText(index, (i, buffer, length) =>
                    NativeMethods.acacia_audio_clip_get_cue_text(Handle, i, 0, buffer, length)
                );
                string note = AudioInterop.ReadText(index, (i, buffer, length) =>
                    NativeMethods.acacia_audio_clip_get_cue_text(Handle, i, 1, buffer, length)
                );
                cues[index] = new(cue.Id, cue.Frame, label, note);
            }
            return cues;
        }
    }

    public unsafe AudioSampleLoop[] SampleLoops
    {
        get
        {
            int count = NativeMethods.acacia_audio_clip_get_loop_count(Handle);
            if (count < 0)
                throw AudioException.Failure("Audio sample loop count read failed");
            var loops = new AudioSampleLoop[count];
            for (uint index = 0; index < count; index++)
            {
                FfiAudioSampleLoop loop;
                AudioInterop.Check(
                    NativeMethods.acacia_audio_clip_get_loop(Handle, index, (IntPtr)(&loop)),
                    "Audio sample loop read failed"
                );
                loops[index] = new(loop.Id, loop.Kind, loop.Start, loop.End, loop.Fraction, loop.PlayCount);
            }
            return loops;
        }
    }

    public static unsafe AssetHandle<AudioClipAsset> Generated(
        AudioWaveform waveform,
        double hz,
        double seconds,
        int sampleRate = 48_000
    )
    {
        EnumGuards.ThrowIfUndefined(waveform, nameof(waveform));
        AudioGuards.RequireNonNegative(hz, nameof(hz));
        AudioGuards.RequireNonNegative(seconds, nameof(seconds));
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(sampleRate);

        byte* idBytes = stackalloc byte[16];
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_clip_generated(
                (byte)waveform,
                hz,
                seconds,
                (uint)sampleRate,
                (IntPtr)idBytes,
                (IntPtr)(&handle)
            ),
            "Audio clip generation failed"
        );
        return FromNative(idBytes, handle);
    }

    internal static unsafe AssetHandle<AudioClipAsset> FromNative(byte* idBytes, ulong handle)
    {
        try
        {
            var id = AssetId.FromUuid(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16)));
            return new AssetHandle<AudioClipAsset>(
                AssetRef<AudioClipAsset>.From(id),
                handle,
                new AudioClipAsset(id, handle)
            );
        }
        catch
        {
            NativeMethods.acacia_asset_handle_release(handle);
            throw;
        }
    }
}
