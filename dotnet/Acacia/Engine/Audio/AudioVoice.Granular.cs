namespace Acacia.Engine.Audio;

public readonly partial struct AudioVoice
{
    /// <summary>Last accepted grain configuration. Pool capacity cannot be changed.</summary>
    public unsafe AudioGranularOptions Granular
    {
        get
        {
            FfiAudioGranularOptions value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_get_granular(Id.NativeValue, (IntPtr)(&value)),
                "Granular read failed"
            );
            return AudioGranularOptions.From(value);
        }
        set
        {
            FfiAudioGranularOptions native = value.ToNative();
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_set_granular(Id.NativeValue, (IntPtr)(&native)),
                "Granular change failed"
            );
        }
    }

    /// <summary>
    /// Source playhead and grain pool state from the last render block. Position is independent of the voice's elapsed
    /// time.
    /// </summary>
    public unsafe AudioGranularStatus GranularStatus
    {
        get
        {
            FfiAudioGranularStatus value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_get_granular_status(Id.NativeValue, (IntPtr)(&value)),
                "Granular status failed"
            );
            return new(value.PlayheadSeconds, (int)value.ActiveGrains, (long)value.DroppedGrains);
        }
    }

    /// <summary>Move future grain origins, optionally interpolating. Existing grains finish normally.</summary>
    public void SeekGranular(double seconds, float interpolationSeconds = 0)
    {
        AudioGuards.RequireParameter(
            double.IsFinite(seconds)
                && seconds >= 0
                && float.IsFinite(interpolationSeconds)
                && interpolationSeconds is >= 0 and <= 600,
            "granular seek",
            "requires a position inside the clip and interpolation in 0..=600 seconds"
        );
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_seek_granular(Id.NativeValue, seconds, interpolationSeconds),
            "Granular seek failed"
        );
    }
}
