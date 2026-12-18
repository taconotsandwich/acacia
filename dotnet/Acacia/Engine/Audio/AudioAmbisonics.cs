using System.Numerics;

namespace Acacia.Engine.Audio;

public static class AudioAmbisonics
{
    public static unsafe AudioChannelMixMatrix EncodingMatrix(AudioAmbisonicFormat format, Vector3 direction)
    {
        float[] gains = new float[4];
        fixed (float* pointer = gains)
            AudioInterop.Check(
                NativeMethods.acacia_audio_ambisonic_encoding_matrix(
                    (byte)format,
                    direction.X,
                    direction.Y,
                    direction.Z,
                    (IntPtr)pointer,
                    4
                ),
                "Ambisonic encoding matrix failed"
            );
        return new(1, 4, gains);
    }

    public static unsafe AudioChannelMixMatrix ConversionMatrix(
        AudioAmbisonicFormat source,
        AudioAmbisonicFormat destination
    )
    {
        float[] gains = new float[16];
        fixed (float* pointer = gains)
            AudioInterop.Check(
                NativeMethods.acacia_audio_ambisonic_conversion_matrix(
                    (byte)source,
                    (byte)destination,
                    (IntPtr)pointer,
                    16
                ),
                "Ambisonic conversion matrix failed"
            );
        return new(4, 4, gains);
    }

    public static unsafe AudioChannelMixMatrix RotationMatrix(AudioAmbisonicFormat format, Quaternion rotation)
    {
        float[] gains = new float[16];
        fixed (float* pointer = gains)
            AudioInterop.Check(
                NativeMethods.acacia_audio_ambisonic_rotation_matrix(
                    (byte)format,
                    rotation.X,
                    rotation.Y,
                    rotation.Z,
                    rotation.W,
                    (IntPtr)pointer,
                    16
                ),
                "Ambisonic rotation matrix failed"
            );
        return new(4, 4, gains);
    }

    public static unsafe AudioChannelMixMatrix DecodingMatrix(AudioAmbisonicFormat format, AudioSpeakerLayout output)
    {
        ArgumentNullException.ThrowIfNull(output);
        FfiAudioSpeakerLayout layout = output.ToNative();
        float[] gains = new float[output.Channels * 4];
        fixed (float* pointer = gains)
            AudioInterop.Check(
                NativeMethods.acacia_audio_ambisonic_decoding_matrix(
                    (byte)format,
                    (IntPtr)(&layout),
                    (IntPtr)pointer,
                    (uint)gains.Length
                ),
                "Ambisonic decoding matrix failed"
            );
        return new(4, output.Channels, gains);
    }
}
