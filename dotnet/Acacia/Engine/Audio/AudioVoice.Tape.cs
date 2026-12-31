namespace Acacia.Engine.Audio;

public readonly partial struct AudioVoice
{
    /// <summary>Last accepted clip transport target, from zero (held) to one (normal).</summary>
    public float TapeSpeed
    {
        get
        {
            ThrowIfInvalid();
            float value = NativeMethods.acacia_audio_voice_get_tape_speed(Id.NativeValue);
            if (!float.IsFinite(value))
                throw AudioException.Failure("Tape speed read failed");
            return value;
        }
    }

    /// <summary>
    /// Ramp a buffered or encoded clip's speed and source amplitude together. Zero holds the cursor, one restores
    /// transport; voice playback rate/volume stay unchanged. Pause holds the ramp.
    /// </summary>
    public void SetTapeSpeed(float speed, AudioFade ramp = default)
    {
        AudioGuards.RequireParameter(
            float.IsFinite(speed) && speed is >= 0f and <= 1f,
            "tape speed",
            "must be finite and in 0..=1"
        );
        _ = AudioGuards.FadeMilliseconds(ramp, nameof(ramp));
        ThrowIfInvalid();
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_set_tape_speed(Id.NativeValue, speed, ramp.Seconds, (byte)ramp.Shape),
            "Tape speed change failed"
        );
    }
}
