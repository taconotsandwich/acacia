namespace Acacia.Engine.Audio;

public readonly partial struct AudioVoice
{
    public unsafe AudioChannelMixMatrix? MixMatrix
    {
        get
        {
            ThrowIfInvalid();
            ushort inputs = 0,
                outputs = 0;
            byte present = 0;
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_get_mix_matrix_info(
                    Id.NativeValue,
                    (IntPtr)(&inputs),
                    (IntPtr)(&outputs),
                    (IntPtr)(&present)
                ),
                "Voice matrix query failed"
            );
            if (present == 0)
                return null;
            AudioSpeakerLayout.RequireChannels(inputs);
            AudioSpeakerLayout.RequireChannels(outputs);
            float[] gains = new float[inputs * outputs];
            fixed (float* pointer = gains)
                AudioInterop.Check(
                    NativeMethods.acacia_audio_voice_get_mix_matrix_gains(
                        Id.NativeValue,
                        (IntPtr)pointer,
                        (uint)gains.Length
                    ),
                    "Voice matrix read failed"
                );
            return new(inputs, outputs, gains);
        }
        set
        {
            ThrowIfInvalid();
            using var pins = new AudioMixMatrixPins(value);
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_set_mix_matrix(Id.NativeValue, pins.Pointer),
                "Voice matrix update failed"
            );
        }
    }
}
