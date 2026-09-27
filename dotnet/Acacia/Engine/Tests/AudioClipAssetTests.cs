using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioClipAssetTests
{
    [Theory]
    [InlineData(AudioWaveform.Sine)]
    [InlineData(AudioWaveform.Square)]
    [InlineData(AudioWaveform.Sawtooth)]
    [InlineData(AudioWaveform.Triangle)]
    [InlineData(AudioWaveform.Noise)]
    public void GeneratedClipsReportMetadataAndReleaseTheirNativeOwnership(AudioWaveform waveform)
    {
        using var handle = AudioClipAsset.Generated(waveform, 440, 0.001);
        Assert.True(handle.IsLoaded);
        Assert.True(handle.IsDone);
        Assert.Equal(1f, handle.Progress);
        Assert.Null(handle.Error);
        var clip = handle.Asset;
        Assert.False(clip.Id.IsEmpty);
        Assert.Equal(clip.Id, handle.Ref.Id);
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
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioClipAsset.Generated((AudioWaveform)255, 440, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioClipAsset.Generated(AudioWaveform.Sine, double.NaN, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioClipAsset.Generated(AudioWaveform.Sine, -1, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioClipAsset.Generated(AudioWaveform.Sine, 440, double.PositiveInfinity));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioClipAsset.Generated(AudioWaveform.Sine, 440, -1));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioClipAsset.Generated(AudioWaveform.Sine, 440, 1, 0));
        Assert.Throws<InvalidOperationException>(() => AudioClipAsset.Generated(AudioWaveform.Sine, 440, double.MaxValue));
    }
}
