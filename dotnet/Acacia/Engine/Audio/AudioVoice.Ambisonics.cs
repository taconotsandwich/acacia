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

    /// <summary>
    /// Rotate the ACN/SN3D soundfield this voice plays, of <paramref name="order"/> (1 to 5) in Ambisonics axes.
    /// </summary>
    public void RotateSoundfield(AmbisonicOrder order, Quaternion rotation)
    {
        order.Validate();
        AudioGuards.RequireParameter(
            float.IsFinite(rotation.X)
                && float.IsFinite(rotation.Y)
                && float.IsFinite(rotation.Z)
                && float.IsFinite(rotation.W)
                && rotation != new Quaternion(),
            "ambisonic soundfield",
            "soundfield rotation must be finite and nonzero"
        );

        StatusCode status = NativeMethods.acacia_audio_rotate_soundfield(
            Id.NativeValue,
            order.Value,
            rotation.X,
            rotation.Y,
            rotation.Z,
            rotation.W
        );
        AudioInterop.Check(status, "Audio soundfield rotation failed");
    }
}
