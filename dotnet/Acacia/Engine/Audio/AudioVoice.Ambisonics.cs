using System.Numerics;

namespace Acacia.Engine.Audio;

public readonly partial struct AudioVoice
{
    public unsafe AudioAmbisonicOptions? Ambisonic
    {
        get
        {
            FfiAudioAmbisonicOptions options;
            byte present;
            ThrowIfInvalid();
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_get_ambisonic_options(
                    Id.NativeValue,
                    (IntPtr)(&options),
                    (IntPtr)(&present)
                ),
                "Ambisonic options query failed"
            );
            return present == 0 ? null : AudioAmbisonicOptions.From(options);
        }
    }

    public Quaternion AmbisonicRotation
    {
        get => Ambisonic?.Rotation ?? throw new InvalidOperationException("Voice is not ambisonic.");
        set
        {
            _ = new AudioAmbisonicOptions { Rotation = value }.ToNative();
            ThrowIfInvalid();
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_set_ambisonic_rotation(
                    Id.NativeValue,
                    value.X,
                    value.Y,
                    value.Z,
                    value.W
                ),
                "Ambisonic rotation failed"
            );
        }
    }
}
