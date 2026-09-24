using System.Runtime.InteropServices;

using Xunit;

namespace Acacia.Engine.Tests;

public class AudioAnalysisTests
{
    private static int Offset<T>(string field) => Marshal.OffsetOf<T>(field).ToInt32();

    [Fact]
    public void FfiAudioSpectrumSnapshot_MatchesNativeLayout()
    {
        Assert.Equal(32, Marshal.SizeOf<FfiAudioSpectrumSnapshot>());
        Assert.Equal(0, Offset<FfiAudioSpectrumSnapshot>(nameof(FfiAudioSpectrumSnapshot.SampleRate)));
        Assert.Equal(4, Offset<FfiAudioSpectrumSnapshot>(nameof(FfiAudioSpectrumSnapshot.WindowSize)));
        Assert.Equal(8, Offset<FfiAudioSpectrumSnapshot>(nameof(FfiAudioSpectrumSnapshot.DspSample)));
        Assert.Equal(16, Offset<FfiAudioSpectrumSnapshot>(nameof(FfiAudioSpectrumSnapshot.Sequence)));
        Assert.Equal(24, Offset<FfiAudioSpectrumSnapshot>(nameof(FfiAudioSpectrumSnapshot.Rms)));
    }

    [Fact]
    public void FfiAudioLoudnessSnapshot_MatchesNativeLayout()
    {
        Assert.Equal(48, Marshal.SizeOf<FfiAudioLoudnessSnapshot>());
        Assert.Equal(0, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.MomentaryLufs)));
        Assert.Equal(4, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.ShortTermLufs)));
        Assert.Equal(8, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.IntegratedLufs)));
        Assert.Equal(12, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.MaxMomentaryLufs)));
        Assert.Equal(16, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.MaxShortTermLufs)));
        Assert.Equal(20, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.TruePeakDbtp)));
        Assert.Equal(24, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.SampleRate)));
        Assert.Equal(32, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.DspSample)));
        Assert.Equal(40, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.Sequence)));
    }

    [Fact]
    public void SpectrumOptions_DefaultLikeTheRustOptions()
    {
        var options = new AudioSpectrumOptions();
        Assert.Equal(2048, options.WindowSize);
        Assert.Equal(AudioSpectrumWindow.Hann, options.Window);
        Assert.Equal(0, options.HopSize);
    }

    [Fact]
    public void StartSpectrum_BadOptions_ThrowBeforeNativeCall()
    {
        foreach (int windowSize in new[] { 0, -2048, 64, 1000, 32_768 })
            Assert.Throws<ArgumentOutOfRangeException>(() => AudioMixer.StartSpectrum(AudioBusId.Master, new AudioSpectrumOptions { WindowSize = windowSize }));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioMixer.StartSpectrum(AudioBusId.Master, new AudioSpectrumOptions { HopSize = -1 }));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioMixer.StartSpectrum(AudioBusId.Master, new AudioSpectrumOptions { HopSize = 2049 }));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioMixer.StartSpectrum(AudioBusId.Master, new AudioSpectrumOptions { Window = (AudioSpectrumWindow)4 }));
        Assert.Throws<ArgumentNullException>(() => AudioMixer.ReadSpectrum(AudioBusId.Master, null!));
    }

    [Fact]
    public void AnEmptySnapshot_ReadsAsSilence()
    {
        var snapshot = new AudioSpectrumSnapshot();
        Assert.Null(snapshot.Peak());
        Assert.Equal(0f, snapshot.BinWidthHz());
        Assert.Equal(0f, snapshot.MagnitudeAt(440f));
        Assert.Equal(0f, snapshot.CentroidHz());

        snapshot = new AudioSpectrumSnapshot { Magnitudes = [0f, 1f, 0f], SampleRate = 8, WindowSize = 4 };
        Assert.Equal(2f, snapshot.BinWidthHz());
        var peak = snapshot.Peak();
        Assert.NotNull(peak);
        Assert.Equal((2f, 1f), peak.Value);
        Assert.Equal(0f, snapshot.MagnitudeAt(-1f));
        Assert.Equal(0f, snapshot.MagnitudeAt(float.NaN));
        Assert.Equal(1f, snapshot.MagnitudeAt(2.9f));
        Assert.Equal(0f, snapshot.MagnitudeAt(100f));
        Assert.Equal(2f, snapshot.CentroidHz());
    }

    [Fact]
    public void WithoutAWorld_EveryCallThrows()
    {
        Assert.Throws<InvalidOperationException>(() => AudioMixer.StartSpectrum(AudioBusId.Master, new AudioSpectrumOptions()));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.StopSpectrum(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.IsSpectrumRunning(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.Spectrum(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.ReadSpectrum(AudioBusId.Master, new AudioSpectrumSnapshot()));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.StartLoudness(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.StopLoudness(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.IsLoudnessRunning(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.ResetLoudness(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.Loudness(AudioBusId.Master));
    }
}
