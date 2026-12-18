using System.Numerics;

namespace Acacia.Engine.Audio;

/// <summary>An ambisonic order from first (1) to fifth (5), mirroring Rust <c>AmbisonicOrder</c>.</summary>
public readonly record struct AmbisonicOrder
{
    public byte Value { get; }

    public AmbisonicOrder() => Value = 1;

    public AmbisonicOrder(byte value)
    {
        if (value is < 1 or > 5)
            throw new ArgumentOutOfRangeException(nameof(value), value, "Ambisonic order must be between 1 and 5.");
        Value = value;
    }

    public ushort ChannelCount
    {
        get
        {
            Validate();
            ushort side = (ushort)(Value + 1);
            return (ushort)(side * side);
        }
    }

    public void Validate()
    {
        if (Value is < 1 or > 5)
            throw new ArgumentOutOfRangeException(nameof(Value), Value, "Ambisonic order must be between 1 and 5.");
    }

    /// <summary>Encodes mono at a direction in the Ambisonics axes: X forward, Y left, Z up.</summary>
    public AudioChannelMixMatrix EncodingMatrix(Vector3 direction) => AudioSoundfield.EncodingMatrix(this, direction);

    /// <summary>Decodes an ACN/SN3D soundfield to named speakers.</summary>
    public AudioChannelMixMatrix DecodingMatrix(AudioSpeakerLayout output) =>
        AudioSoundfield.DecodingMatrix(this, output);

    /// <summary>
    /// Decodes an ACN/SN3D soundfield to named speakers with an active rotation in the Ambisonics axes.
    /// </summary>
    public AudioChannelMixMatrix RotatedDecodingMatrix(AudioSpeakerLayout output, Quaternion rotation) =>
        AudioSoundfield.DecodingMatrix(this, output, rotation);
}
