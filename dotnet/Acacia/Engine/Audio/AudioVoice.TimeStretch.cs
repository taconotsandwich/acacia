namespace Acacia.Engine.Audio;

public readonly partial struct AudioVoice
{
    public unsafe AudioTimeStretchOptions TimeStretch
    {
        get
        {
            ThrowIfInvalid();
            float tempo = 0,
                transpose = 0;
            byte quality = 0;
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_get_time_stretch(
                    Id.NativeValue,
                    (IntPtr)(&tempo),
                    (IntPtr)(&transpose),
                    (IntPtr)(&quality)
                ),
                "Time stretch read failed"
            );
            return new(tempo, transpose, (AudioTimeStretchQuality)quality);
        }
        set
        {
            value.Validate();
            ThrowIfInvalid();
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_set_time_stretch(
                    Id.NativeValue,
                    value.Tempo,
                    value.TransposeSemitones,
                    (byte)value.Quality
                ),
                "Time stretch update failed"
            );
        }
    }

    public float Tempo
    {
        get => TimeStretch.Tempo;
        set
        {
            if (!float.IsFinite(value) || value < 0.25f || value > 4)
                throw new ArgumentOutOfRangeException(nameof(value));
            ThrowIfInvalid();
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_set_tempo(Id.NativeValue, value),
                "Tempo update failed"
            );
        }
    }

    public float TransposeSemitones
    {
        get => TimeStretch.TransposeSemitones;
        set
        {
            if (!float.IsFinite(value) || value < -24 || value > 24)
                throw new ArgumentOutOfRangeException(nameof(value));
            ThrowIfInvalid();
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_set_transpose_semitones(Id.NativeValue, value),
                "Transposition update failed"
            );
        }
    }

    /// <summary>Maximum native source frames read ahead. Already buffered clips have no added output delay.</summary>
    public unsafe uint TimeStretchLookaheadFrames
    {
        get
        {
            ThrowIfInvalid();
            uint frames = 0;
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_get_time_stretch_lookahead(Id.NativeValue, (IntPtr)(&frames)),
                "Time stretch lookahead read failed"
            );
            return frames;
        }
    }
}
