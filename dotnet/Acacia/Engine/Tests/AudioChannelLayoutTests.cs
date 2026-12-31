using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioChannelLayoutTests
{
    [Fact]
    public void WaveMasksPreserveOrderAndValidateSpeakerIdentity()
    {
        Assert.Equal(22, Marshal.SizeOf<FfiAudioSpeakerLayout>());
        var side = AudioSpeakerLayout.FromWaveMask(0x60f, 6);
        var rear = AudioSpeakerLayout.FromWaveMask(0x3f, 6);
        Assert.Equal(AudioSpeakerLayout.Surround51.Speakers.ToArray(), side.Speakers.ToArray());
        Assert.Equal(AudioSpeaker.BackLeft, rear.Speakers[4]);
        Assert.Equal(0x60fu, side.WaveMask);
        Assert.Equal(0x3fu, rear.WaveMask);
        Assert.True(AudioSpeakerLayout.ForChannels(6).IsDiscrete);
        Assert.Null(AudioSpeakerLayout.ForChannels(6).WaveMask);
        Assert.Null(new AudioSpeakerLayout([AudioSpeaker.FrontRight, AudioSpeaker.FrontLeft]).WaveMask);
        AudioException duplicate = AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            _ = new AudioSpeakerLayout([AudioSpeaker.FrontLeft, AudioSpeaker.FrontLeft])
        );
        Assert.Equal("invalid audio parameter channel layout: speaker layout contains a duplicate", duplicate.Message);
        AudioException empty = AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            _ = new AudioSpeakerLayout([])
        );
        Assert.Equal(
            "invalid audio parameter channel layout: speaker layout must contain 1..=18 unique speakers",
            empty.Message
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => new AudioSpeakerLayout([(AudioSpeaker)255]));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => AudioSpeakerLayout.FromWaveMask(0x60f, 8));
        AudioException discrete = AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            AudioSpeakerLayout.Discrete(65)
        );
        Assert.Equal("invalid audio parameter channel layout: channel count must be in 1..=64", discrete.Message);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => AudioSpeakerLayout.FromWaveMask(0x3, 0));
    }

    [Fact]
    public void NativeDownmixRoutesCenterAndSurroundWhileDiscardingLfe()
    {
        var matrix = AudioChannelMixMatrix.ForLayouts(AudioSpeakerLayout.Surround51, AudioSpeakerLayout.Stereo);
        float[] output = new float[2];
        matrix.Process([1, 2, 4, 1000, 8, 16], output);
        float half = MathF.Sqrt(0.5f);
        Assert.Equal(1 + 12 * half, output[0], 5);
        Assert.Equal(2 + 20 * half, output[1], 5);
        Assert.Equal(0f, matrix.GetGain(0, 3));
        Assert.Equal(0f, matrix.GetGain(1, 3));
    }

    [Fact]
    public void UpmixAndReorderedSpeakersUseTheSharedMatrix()
    {
        var matrix = AudioChannelMixMatrix.ForLayouts(AudioSpeakerLayout.Stereo, AudioSpeakerLayout.Surround714);
        float[] output = new float[12];
        matrix.Process([0.25f, -0.5f], output);
        Assert.Equal(new float[] { 0.25f, -0.5f, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 }, output);
        var swapped = AudioChannelMixMatrix.ForLayouts(
            AudioSpeakerLayout.Stereo,
            new AudioSpeakerLayout([AudioSpeaker.FrontRight, AudioSpeaker.FrontLeft])
        );
        float[] stereo = new float[2];
        swapped.Process([1, 2], stereo);
        Assert.Equal(new float[] { 2, 1 }, stereo);
    }

    [Fact]
    public void ExplicitGainsSupportInversionAndRejectPartialOrOverlappingFrames()
    {
        float[] authored = [0, -1, 2, 0];
        var matrix = new AudioChannelMixMatrix(2, 2, authored);
        authored[1] = 0;
        float[] output = new float[4];
        matrix.Process([1, 2, 3, 4], output);
        Assert.Equal(new float[] { -2, 2, -4, 6 }, output);
        AudioException frames = AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            matrix.Process(new float[3], output)
        );
        Assert.Equal(
            "invalid audio parameter channel layout: "
                + "matrix input and output must contain the same number of complete frames",
            frames.Message
        );
        Assert.Throws<ArgumentException>(() => matrix.Process(output, output));
        Assert.Equal(new float[] { -2, 2, -4, 6 }, output);
        AudioException gain = AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            matrix.SetGain(0, 0, float.NaN)
        );
        Assert.Equal(
            "invalid audio parameter channel layout: matrix channel index must be in range and gain must be finite",
            gain.Message
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => matrix.SetGain(2, 0, 1));
        AudioException connections = AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            _ = new AudioChannelMixMatrix(2, 2, new float[3])
        );
        Assert.Equal(
            "invalid audio parameter channel layout: "
                + "matrix requires 1..=64 input/output channels and exactly one finite gain per connection",
            connections.Message
        );
        Assert.Null(matrix.GetGain(2, 0));
        Assert.Null(matrix.GetGain(0, -1));
        matrix.SetGain(0, 1, 0.5f);
        Assert.Equal(0.5f, matrix.GetGain(0, 1));
        matrix.Process([1, 2, 3, 4], output);
        Assert.Equal(new float[] { 1, 2, 2, 6 }, output);
        matrix.Process([], []);
    }
}
