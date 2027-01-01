using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioClipAssetTests
{
    [Fact]
    public void ClipLayoutAssignmentHasIndependentOwnershipAndRejectsChannelMismatch()
    {
        using var original = RuntimeAudioClip.Generated(AudioWaveform.Sine, 440, 0.01);
        Assert.Equal(AudioSpeakerLayout.Mono.Speakers.ToArray(), original.Asset.SpeakerLayout.Speakers.ToArray());
        using var assigned = original.Asset.WithSpeakerLayout(new AudioSpeakerLayout([AudioSpeaker.FrontLeft]));
        Assert.NotEqual(original.Asset.Id, assigned.Asset.Id);
        Assert.Equal(new[] { AudioSpeaker.FrontLeft }, assigned.Asset.SpeakerLayout.Speakers.ToArray());
        Assert.Equal(new[] { AudioSpeaker.FrontCenter }, original.Asset.SpeakerLayout.Speakers.ToArray());
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            original.Asset.WithSpeakerLayout(AudioSpeakerLayout.Stereo)
        );
        Assert.Throws<ArgumentNullException>(() => original.Asset.WithSpeakerLayout(null!));
        original.Dispose();
        var clip = assigned.Asset;
        Assert.Equal(0.01, clip.Duration);
        Assert.Equal(new[] { AudioSpeaker.FrontLeft }, clip.SpeakerLayout.Speakers.ToArray());
        assigned.Dispose();
        Assert.Throws<InvalidOperationException>(() => clip.SpeakerLayout);
    }

    [Theory]
    [InlineData(AudioWaveform.Sine)]
    [InlineData(AudioWaveform.Square)]
    [InlineData(AudioWaveform.Sawtooth)]
    [InlineData(AudioWaveform.Triangle)]
    [InlineData(AudioWaveform.Noise)]
    public void GeneratedClipsReportMetadataAndReleaseTheirNativeOwnership(AudioWaveform waveform)
    {
        using var handle = RuntimeAudioClip.Generated(waveform, 440, 0.001);
        var clip = handle.Asset;
        Assert.False(clip.Id.IsEmpty);
        Assert.Equal(0.001, clip.Duration);
        Assert.Equal(1, clip.Channels);
        Assert.Equal(48_000, clip.SampleRate);
        Assert.Equal(AudioClipLoadType.Buffer, clip.LoadType);
        Assert.Empty(clip.Cues);
        Assert.Empty(clip.SampleLoops);
        handle.Dispose();
        Assert.Throws<ObjectDisposedException>(() => handle.Asset);
        Assert.Throws<InvalidOperationException>(() => clip.Duration);
        Assert.Throws<InvalidOperationException>(() => clip.Cues);
        Assert.Throws<InvalidOperationException>(() => clip.SampleLoops);
    }

    [Fact]
    public void InvalidGenerationParametersAreRejected()
    {
        Assert.Equal(16, System.Runtime.InteropServices.Marshal.SizeOf<FfiAudioCue>());
        Assert.Equal(32, System.Runtime.InteropServices.Marshal.SizeOf<FfiAudioSampleLoop>());
        Assert.Throws<ArgumentOutOfRangeException>(() => RuntimeAudioClip.Generated((AudioWaveform)255, 440, 1));
        foreach (
            (double hz, double seconds, int rate) in new[]
            {
                (double.NaN, 1.0, 48_000),
                (-1.0, 1.0, 48_000),
                (440.0, double.PositiveInfinity, 48_000),
                (440.0, -1.0, 48_000),
                (440.0, 1.0, 0),
            }
        )
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                RuntimeAudioClip.Generated(AudioWaveform.Sine, hz, seconds, rate)
            );
        float[] frame = [0f, 0f, 0f, 0f];
        foreach ((int rate, int channels) in new[] { (0, 2), (48_000, 0), (48_000, 3), (48_000, 65), (-1, 2) })
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                RuntimeAudioClip.Buffered(frame, rate, channels)
            );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            RuntimeAudioClip.Generated(AudioWaveform.Sine, 440, double.MaxValue)
        );
    }
}
