using System.Numerics;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioAmbisonicsTests
{
    [Theory]
    [InlineData(AudioAmbisonicFormat.Ambix)]
    [InlineData(AudioAmbisonicFormat.Fuma)]
    public void EncodingRotationAndDecodingKeepWorldDirection(AudioAmbisonicFormat format)
    {
        float[] front = new float[4], left = new float[4], stereo = new float[2];
        AudioAmbisonics.EncodingMatrix(format, Vector3.UnitX).Process([1], front);
        AudioAmbisonics.RotationMatrix(format, Quaternion.CreateFromAxisAngle(Vector3.UnitZ, MathF.PI / 2)).Process(front, left);
        AudioAmbisonics.DecodingMatrix(format, AudioSpeakerLayout.Stereo).Process(left, stereo);
        Assert.Equal(1f, stereo[0], 5);
        Assert.Equal(0f, stereo[1], 5);
        AudioAmbisonics.DecodingMatrix(format, new AudioSpeakerLayout([AudioSpeaker.FrontRight, AudioSpeaker.FrontLeft])).Process(left, stereo);
        Assert.Equal(0f, stereo[0], 5);
        Assert.Equal(1f, stereo[1], 5);
    }

    [Fact]
    public void FormatConversionAppliesFumaNormalizationAndChannelOrder()
    {
        float[] ambix = new float[4], recovered = new float[4];
        AudioAmbisonics.ConversionMatrix(AudioAmbisonicFormat.Fuma, AudioAmbisonicFormat.Ambix).Process([2, 3, 5, 7], ambix);
        Assert.Equal(new float[] { 2 * MathF.Sqrt(2), 5, 7, 3 }, ambix);
        AudioAmbisonics.ConversionMatrix(AudioAmbisonicFormat.Ambix, AudioAmbisonicFormat.Fuma).Process(ambix, recovered);
        for (int index = 0; index < 4; index++) Assert.Equal(new float[] { 2, 3, 5, 7 }[index], recovered[index], 5);
    }

    [Fact]
    public void InvalidSoundfieldsFailBeforePcmProcessing()
    {
        Assert.Throws<InvalidOperationException>(() => AudioAmbisonics.EncodingMatrix(AudioAmbisonicFormat.Ambix, Vector3.Zero));
        Assert.Throws<InvalidOperationException>(() => AudioAmbisonics.RotationMatrix(AudioAmbisonicFormat.Ambix, new Quaternion()));
        Assert.Throws<InvalidOperationException>(() => AudioAmbisonics.ConversionMatrix((AudioAmbisonicFormat)9, AudioAmbisonicFormat.Ambix));
        Assert.Throws<InvalidOperationException>(() => AudioAmbisonics.DecodingMatrix(AudioAmbisonicFormat.Ambix, AudioSpeakerLayout.Discrete(4)));
    }
}
