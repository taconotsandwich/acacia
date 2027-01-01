using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioAnalysisTests
{
    private static int Offset<T>(string field) => Marshal.OffsetOf<T>(field).ToInt32();

    [Fact]
    public void Onset_OptionsLayoutsAndNativeErrors()
    {
        var options = new AudioOnsetOptions();
        Assert.Equal(1024, options.WindowSize);
        Assert.Equal(256, options.HopSize);
        Assert.Equal(1.5f, options.Sensitivity);
        Assert.Equal(200f, options.HistoryMs);
        Assert.Equal(50f, options.MinIntervalMs);
        Assert.Equal(-60f, options.SilenceDb);
        Assert.Equal(64, options.EventCapacity);
        Assert.Equal(56, Marshal.SizeOf<FfiAudioOnsetSnapshot>());
        Assert.Equal(16, Offset<FfiAudioOnsetSnapshot>(nameof(FfiAudioOnsetSnapshot.DspSample)));
        Assert.Equal(48, Offset<FfiAudioOnsetSnapshot>(nameof(FfiAudioOnsetSnapshot.DroppedEvents)));
        Assert.Equal(16, Marshal.SizeOf<FfiAudioOnsetEvent>());
        Assert.Equal(8, Offset<FfiAudioOnsetEvent>(nameof(FfiAudioOnsetEvent.Strength)));
        foreach (
            var invalid in new[]
            {
                options with
                {
                    WindowSize = 1000,
                },
                options with
                {
                    HopSize = 0,
                },
                options with
                {
                    HopSize = 1025,
                },
                options with
                {
                    Sensitivity = float.NaN,
                },
                options with
                {
                    HistoryMs = 0f,
                },
                options with
                {
                    MinIntervalMs = -1f,
                },
                options with
                {
                    SilenceDb = float.PositiveInfinity,
                },
                options with
                {
                    EventCapacity = 0,
                },
                options with
                {
                    EventCapacity = 4097,
                },
            }
        )
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                AudioMixer.StartOnset(AudioBusId.Master, invalid)
            );
        Assert.Equal(
            "invalid audio parameter window_size: must be a power of two in 128..=16384",
            AudioExceptionTests
                .Refused<AudioError.InvalidParameter>(() =>
                    AudioMixer.StartOnset(AudioBusId.Master, options with { WindowSize = 1000 })
                )
                .Message
        );
        Assert.Throws<InvalidOperationException>(() => AudioMixer.StartOnset(AudioBusId.Master, options));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.StopOnset(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.ResetOnset(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.IsOnsetRunning(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.Onset(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.PollOnset(AudioBusId.Master));
    }

    [Fact]
    public void Envelope_OptionsLayoutAndNativeErrors()
    {
        var options = new AudioEnvelopeOptions();
        Assert.Equal(10f, options.AttackMs);
        Assert.Equal(100f, options.ReleaseMs);
        Assert.Equal(256, options.HopSize);
        Assert.Equal(AudioEnvelopeMode.Peak, options.Mode);
        Assert.Equal(24, Marshal.SizeOf<FfiAudioEnvelopeSnapshot>());
        Assert.Equal(8, Offset<FfiAudioEnvelopeSnapshot>(nameof(FfiAudioEnvelopeSnapshot.DspSample)));
        Assert.Equal(16, Offset<FfiAudioEnvelopeSnapshot>(nameof(FfiAudioEnvelopeSnapshot.Sequence)));
        foreach (
            var invalid in new[]
            {
                options with
                {
                    AttackMs = float.NaN,
                },
                options with
                {
                    AttackMs = -1f,
                },
                options with
                {
                    ReleaseMs = float.PositiveInfinity,
                },
                options with
                {
                    ReleaseMs = 60001f,
                },
                options with
                {
                    HopSize = 0,
                },
                options with
                {
                    HopSize = 65537,
                },
            }
        )
            Assert.Equal(
                "invalid audio parameter envelope: attack/release must be finite in 0..=60000 ms, hop size in "
                    + "1..=65536, and sample rate positive",
                AudioExceptionTests
                    .Refused<AudioError.InvalidParameter>(() => AudioMixer.StartEnvelope(AudioBusId.Master, invalid))
                    .Message
            );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioMixer.StartEnvelope(AudioBusId.Master, options with { Mode = (AudioEnvelopeMode)2 })
        );
        Assert.Throws<InvalidOperationException>(() => AudioMixer.StartEnvelope(AudioBusId.Master, options));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.StopEnvelope(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.ResetEnvelope(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.IsEnvelopeRunning(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.Envelope(AudioBusId.Master));
    }

    [Fact]
    public void ConstantQ_DefaultsFrequenciesAndGuardsMatchTheNativeSurface()
    {
        var options = new AudioConstantQOptions();
        Assert.Equal(55f, options.MinHz);
        Assert.Equal(84, options.Bands);
        Assert.Equal(12, options.BandsPerOctave);
        Assert.Equal(1024, options.HopSize);
        var snapshot = new AudioConstantQSnapshot
        {
            MinHz = 55f,
            BandsPerOctave = 12,
            Magnitudes = [0.25f, 0.5f],
        };
        Assert.Equal(110f, snapshot.BandHz(12));
        Assert.Equal((snapshot.BandHz(1), 0.5f), snapshot.Peak()!.Value);
        Assert.Null(new AudioConstantQSnapshot().Peak());
        Assert.Equal(32, Marshal.SizeOf<FfiAudioConstantQSnapshot>());
        Assert.Equal(16, Offset<FfiAudioConstantQSnapshot>(nameof(FfiAudioConstantQSnapshot.DspSample)));
        foreach (
            var invalid in new[]
            {
                options with
                {
                    MinHz = float.NaN,
                },
                options with
                {
                    MinHz = 0f,
                },
                options with
                {
                    Bands = 0,
                },
                options with
                {
                    Bands = 257,
                },
                options with
                {
                    BandsPerOctave = 0,
                },
                options with
                {
                    BandsPerOctave = 97,
                },
                options with
                {
                    HopSize = 0,
                },
                options with
                {
                    HopSize = 65537,
                },
            }
        )
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                AudioMixer.StartConstantQ(AudioBusId.Master, invalid)
            );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioMixer.StartConstantQ(AudioBusId.Master, options with { Window = (AudioSpectrumWindow)6 })
        );
        Assert.Throws<ArgumentNullException>(() => AudioMixer.ReadConstantQ(AudioBusId.Master, null!));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.StartConstantQ(AudioBusId.Master, options));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.StopConstantQ(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.IsConstantQRunning(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.ConstantQ(AudioBusId.Master));
    }

    [Fact]
    public void FfiAudioSpectrumSnapshot_MatchesNativeLayout()
    {
        Assert.Equal(40, Marshal.SizeOf<FfiAudioSpectrumSnapshot>());
        Assert.Equal(0, Offset<FfiAudioSpectrumSnapshot>(nameof(FfiAudioSpectrumSnapshot.SampleRate)));
        Assert.Equal(4, Offset<FfiAudioSpectrumSnapshot>(nameof(FfiAudioSpectrumSnapshot.WindowSize)));
        Assert.Equal(8, Offset<FfiAudioSpectrumSnapshot>(nameof(FfiAudioSpectrumSnapshot.DspSample)));
        Assert.Equal(16, Offset<FfiAudioSpectrumSnapshot>(nameof(FfiAudioSpectrumSnapshot.Sequence)));
        Assert.Equal(24, Offset<FfiAudioSpectrumSnapshot>(nameof(FfiAudioSpectrumSnapshot.Rms)));
        Assert.Equal(28, Offset<FfiAudioSpectrumSnapshot>(nameof(FfiAudioSpectrumSnapshot.FirstBin)));
        Assert.Equal(32, Offset<FfiAudioSpectrumSnapshot>(nameof(FfiAudioSpectrumSnapshot.CentroidHz)));
    }

    [Fact]
    public void FfiAudioLoudnessSnapshot_MatchesNativeLayout()
    {
        Assert.Equal(56, Marshal.SizeOf<FfiAudioLoudnessSnapshot>());
        Assert.Equal(0, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.MomentaryLufs)));
        Assert.Equal(4, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.ShortTermLufs)));
        Assert.Equal(8, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.IntegratedLufs)));
        Assert.Equal(12, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.MaxMomentaryLufs)));
        Assert.Equal(16, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.MaxShortTermLufs)));
        Assert.Equal(20, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.TruePeakDbtp)));
        Assert.Equal(24, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.LoudnessRangeLu)));
        Assert.Equal(28, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.Percentile10Lufs)));
        Assert.Equal(32, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.Percentile95Lufs)));
        Assert.Equal(36, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.SampleRate)));
        Assert.Equal(40, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.DspSample)));
        Assert.Equal(48, Offset<FfiAudioLoudnessSnapshot>(nameof(FfiAudioLoudnessSnapshot.Sequence)));
        Assert.Equal(-69.95f, new AudioLoudnessHistogram().BinLufs(0));
        Assert.Equal(29.95f, new AudioLoudnessHistogram().BinLufs(999), 3);
        Assert.Throws<ArgumentNullException>(() => AudioMixer.ReadLoudnessHistogram(AudioBusId.Master, null!));
    }

    [Fact]
    public void SpectrumOptions_DefaultLikeTheRustOptions()
    {
        var options = new AudioSpectrumOptions();
        Assert.Equal(2048, options.WindowSize);
        Assert.Equal(AudioSpectrumWindow.Hann, options.Window);
        Assert.Equal(0, options.HopSize);
        Assert.Equal(0f, options.MinHz);
        Assert.Null(options.MaxHz);
    }

    [Fact]
    public void StartSpectrum_BadOptions_ThrowBeforeNativeCall()
    {
        foreach (int windowSize in new[] { 0, -2048, 64, 1000, 32_768 })
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                AudioMixer.StartSpectrum(AudioBusId.Master, new AudioSpectrumOptions { WindowSize = windowSize })
            );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            AudioMixer.StartSpectrum(AudioBusId.Master, new AudioSpectrumOptions { HopSize = -1 })
        );
        Assert.Equal(
            "invalid audio parameter hop_size: must be at most the window size",
            AudioExceptionTests
                .Refused<AudioError.InvalidParameter>(() =>
                    AudioMixer.StartSpectrum(AudioBusId.Master, new AudioSpectrumOptions { HopSize = 2049 })
                )
                .Message
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioMixer.StartSpectrum(AudioBusId.Master, new AudioSpectrumOptions { Window = (AudioSpectrumWindow)6 })
        );
        foreach (float minHz in new[] { -1f, float.NaN, float.PositiveInfinity })
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                AudioMixer.StartSpectrum(AudioBusId.Master, new AudioSpectrumOptions { MinHz = minHz })
            );
        foreach (float maxHz in new[] { 99f, float.NaN, float.PositiveInfinity })
            Assert.Equal(
                "invalid audio parameter frequency_range: must be finite and within 0..=Nyquist, with min <= max",
                AudioExceptionTests
                    .Refused<AudioError.InvalidParameter>(() =>
                        AudioMixer.StartSpectrum(
                            AudioBusId.Master,
                            new AudioSpectrumOptions { MinHz = 100f, MaxHz = maxHz }
                        )
                    )
                    .Message
            );
        Assert.Throws<ArgumentNullException>(() => AudioMixer.ReadSpectrum(AudioBusId.Master, null!));
    }

    [Fact]
    public void SelectedBins_UseTheirOriginalFrequencies()
    {
        var snapshot = new AudioSpectrumSnapshot
        {
            Magnitudes = [0.25f, 0.75f],
            Phases = [0.3f, -1f],
            FirstBin = 8,
            SampleRate = 48000,
            WindowSize = 256,
        };
        Assert.Equal(1500f, snapshot.BinHz(0));
        Assert.Equal((1687.5f, 0.75f), snapshot.Peak()!.Value);
        Assert.Equal(0.25f, snapshot.MagnitudeAt(1500f));
        Assert.Equal(0f, snapshot.MagnitudeAt(1312.5f));
        Assert.Equal(0f, snapshot.MagnitudeAt(1875f));
        Assert.Equal(1640.625f, snapshot.CentroidHz());
    }

    [Fact]
    public void AnEmptySnapshot_ReadsAsSilence()
    {
        var snapshot = new AudioSpectrumSnapshot();
        Assert.Null(snapshot.Peak());
        Assert.Equal(0f, snapshot.BinWidthHz());
        Assert.Equal(0f, snapshot.MagnitudeAt(440f));
        Assert.Equal(0f, snapshot.CentroidHz());

        snapshot = new AudioSpectrumSnapshot
        {
            Magnitudes = [0f, 1f, 0f],
            SampleRate = 8,
            WindowSize = 4,
        };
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
        Assert.Throws<InvalidOperationException>(() =>
            AudioMixer.StartSpectrum(AudioBusId.Master, new AudioSpectrumOptions())
        );
        Assert.Throws<InvalidOperationException>(() => AudioMixer.StopSpectrum(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.IsSpectrumRunning(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.Spectrum(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() =>
            AudioMixer.ReadSpectrum(AudioBusId.Master, new AudioSpectrumSnapshot())
        );
        Assert.Throws<InvalidOperationException>(() => AudioMixer.StartLoudness(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.StopLoudness(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.IsLoudnessRunning(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.ResetLoudness(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.Loudness(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.LoudnessHistogram(AudioBusId.Master));
        Assert.Throws<InvalidOperationException>(() =>
            AudioMixer.ReadLoudnessHistogram(AudioBusId.Master, new AudioLoudnessHistogram())
        );
    }
}
