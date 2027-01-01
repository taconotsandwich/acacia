using System.Numerics;

namespace Acacia.Engine.Audio;

/// <summary>An ambisonic order from first (1) to fifth (5), the first when unset.</summary>
public readonly record struct AmbisonicOrder
{
    private readonly byte _aboveFirst;

    /// <summary>The order <paramref name="value"/>, from 1 to 5.</summary>
    public AmbisonicOrder(byte value)
    {
        AudioGuards.RequireParameter(value is >= 1 and <= 5, "order", "must be between 1 and 5");
        _aboveFirst = (byte)(value - 1);
    }

    /// <summary>The order as a number, from 1 to 5.</summary>
    public byte Value => (byte)(_aboveFirst + 1);

    /// <summary>How many channels a soundfield of this order has.</summary>
    public int ChannelCount => (Value + 1) * (Value + 1);

    public override string ToString() => $"{nameof(AmbisonicOrder)} {{ Value = {Value} }}";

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
