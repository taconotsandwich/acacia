using System.Numerics;

namespace Acacia.Engine.Audio;

/// <summary>Soundfields of order 1 to 5, as ACN channels with SN3D normalization.</summary>
public static class AudioSoundfield
{
    /// <summary>Encodes mono at a direction in the Ambisonics axes: X forward, Y left, Z up.</summary>
    public static unsafe AudioChannelMixMatrix EncodingMatrix(AmbisonicOrder order, Vector3 direction)
    {
        order.Validate();
        ushort channels = order.ChannelCount;
        float[] gains = new float[channels];
        fixed (float* pointer = gains)
            AudioInterop.Check(
                NativeMethods.acacia_audio_output_soundfield_encoding_matrix(
                    order.Value,
                    direction.X,
                    direction.Y,
                    direction.Z,
                    (IntPtr)pointer,
                    (uint)gains.Length
                ),
                "Soundfield encoding matrix failed"
            );
        return new(1, channels, gains);
    }

    /// <summary>
    /// Decodes to named speakers, with the field actively rotated in the Ambisonics axes. Play a clip of this order by
    /// passing the result as its mix matrix.
    /// </summary>
    public static unsafe AudioChannelMixMatrix DecodingMatrix(
        AmbisonicOrder order,
        AudioSpeakerLayout output,
        Quaternion? rotation = null
    )
    {
        ArgumentNullException.ThrowIfNull(output);
        order.Validate();
        ushort channels = order.ChannelCount;
        Quaternion turn = rotation ?? Quaternion.Identity;
        FfiAudioSpeakerLayout layout = output.ToNative();
        float[] gains = new float[output.Channels * channels];
        fixed (float* pointer = gains)
            AudioInterop.Check(
                NativeMethods.acacia_audio_output_soundfield_decoding_matrix(
                    order.Value,
                    (IntPtr)(&layout),
                    turn.X,
                    turn.Y,
                    turn.Z,
                    turn.W,
                    (IntPtr)pointer,
                    (uint)gains.Length
                ),
                "Soundfield decoding matrix failed"
            );
        return new(channels, output.Channels, gains);
    }
}
