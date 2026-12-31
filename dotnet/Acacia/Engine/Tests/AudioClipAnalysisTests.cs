using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioClipAnalysisTests
{
    [Fact]
    public void SelectedRange_ExcludesSurroundingAudioAndRetainsSourceClock()
    {
        using var memory = AudioMemory.Create();
        using var clip = AudioClipAsset.Buffered([1f, 0.25f, -0.5f, 0.75f, 1f], 48_000, 1);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            AudioClipAnalysis.Create(clip.Asset, memory, new AudioClipAnalysisOptions { StartFrame = 3, EndFrame = 2 })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            AudioClipAnalysis.Create(clip.Asset, memory, new AudioClipAnalysisOptions { StartFrame = 1, EndFrame = 6 })
        );
        using var analysis = AudioClipAnalysis.Create(
            clip.Asset,
            memory,
            new AudioClipAnalysisOptions
            {
                StartFrame = 1,
                EndFrame = 4,
                Envelope = new AudioEnvelopeOptions { AttackMs = 0, ReleaseMs = 0 },
            }
        );
        clip.Dispose();
        Assert.Equal(1UL, analysis.Progress.StartFrame);
        Assert.Equal(3UL, analysis.Progress.TotalFrames);
        Assert.Equal(2UL, analysis.Step(2).ProcessedFrames);
        var result = analysis.Step();
        Assert.Equal(AudioClipAnalysisState.Finished, result.State);
        Assert.Equal(3UL, result.ProcessedFrames);
        Assert.Equal(0.75f, result.Peak);
        Assert.InRange(result.Rms, 0.54006f, 0.54007f);
        Assert.Equal(4UL, analysis.Envelope!.Value.DspSample);
        Assert.Equal(4UL, analysis.Loudness!.Value.DspSample);
        analysis.Dispose();
        Assert.Equal(0UL, memory.Usage().ReservedBytes);
    }

    [Fact]
    public async Task IndependentJob_OwnsClipAndRunsEveryAnalyzerOnWorker()
    {
        using var analysisMemory = AudioMemory.Create();
        var handle = AudioClipAsset.Generated(AudioWaveform.Sine, 1500, 0.04);
        using var analysis = AudioClipAnalysis.Create(
            handle.Asset,
            analysisMemory,
            new AudioClipAnalysisOptions
            {
                Envelope = new AudioEnvelopeOptions { AttackMs = 0, ReleaseMs = 0 },
                Spectrum = new AudioSpectrumOptions
                {
                    WindowSize = 256,
                    HopSize = 256,
                    MinHz = 1125,
                    MaxHz = 1875,
                },
                ConstantQ = new AudioConstantQOptions
                {
                    MinHz = 1500,
                    Bands = 1,
                    HopSize = 256,
                },
                Onset = new AudioOnsetOptions(),
            }
        );
        handle.Dispose();
        Assert.Equal(AudioClipAnalysisState.Ready, analysis.Progress.State);
        Assert.Null(analysis.Loudness);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => analysis.Step(0));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () => analysis.Step(65537));
        Assert.Equal(0ul, analysis.Progress.ProcessedFrames);
        var progress = await Task.Run(() =>
        {
            AudioClipAnalysisProgress current;
            do
            {
                current = analysis.Step(333);
            } while (current.State != AudioClipAnalysisState.Finished);
            return current;
        });
        Assert.Equal(1920ul, progress.ProcessedFrames);
        Assert.Equal(1920ul, progress.TotalFrames);
        Assert.Equal(48000u, progress.SampleRate);
        Assert.Equal(1, progress.Channels);
        Assert.InRange(progress.Peak, 0.499f, 0.501f);
        Assert.InRange(progress.Rms, 0.353f, 0.354f);
        Assert.Null(analysis.Error);
        Assert.Equal(progress, analysis.Step());
        Assert.Equal(1920ul, analysis.Loudness!.Value.DspSample);
        Assert.InRange(analysis.Loudness.Value.TruePeakDbtp, -6.4f, -5.8f);
        Assert.Equal(1920ul, analysis.Envelope!.Value.DspSample);
        Assert.Equal(1920ul, analysis.Onset!.Value.DspSample);
        Assert.Equal(1ul, analysis.Onset.Value.OnsetCount);
        Assert.NotNull(analysis.PollOnset());
        Assert.Null(analysis.PollOnset());
        var spectrum = new AudioSpectrumSnapshot();
        var constantQ = new AudioConstantQSnapshot();
        var histogram = new AudioLoudnessHistogram();
        Assert.True(analysis.ReadSpectrum(spectrum));
        Assert.Equal(6, spectrum.FirstBin);
        Assert.Equal(5, spectrum.Magnitudes.Length);
        Assert.Equal(1920ul, spectrum.DspSample);
        Assert.InRange(spectrum.Magnitudes[2], 0.499f, 0.501f);
        Assert.True(analysis.ReadConstantQ(constantQ));
        Assert.Single(constantQ.Magnitudes);
        Assert.Equal(1920ul, constantQ.DspSample);
        Assert.InRange(constantQ.Magnitudes[0], 0.49f, 0.51f);
        Assert.True(analysis.ReadLoudnessHistogram(histogram));
        Assert.Equal(analysis.Loudness, histogram.Snapshot);
        Assert.All(histogram.Counts, count => Assert.Equal(0ul, count));
        var magnitudes = spectrum.Magnitudes;
        Assert.True(analysis.ReadSpectrum(spectrum));
        Assert.Same(magnitudes, spectrum.Magnitudes);
        analysis.Dispose();
        Assert.Throws<ObjectDisposedException>(() => analysis.Step());
        Assert.Throws<ObjectDisposedException>(() => analysis.Progress);
    }

    [Fact]
    public void LayoutAndInvalidCreation_AreChecked()
    {
        using var analysisMemory = AudioMemory.Create();
        Assert.Equal(104, Marshal.SizeOf<FfiAudioClipAnalysisOptions>());
        Assert.Equal(40, Marshal.SizeOf<FfiAudioClipAnalysisProgress>());
        Assert.Equal(
            22,
            Marshal.OffsetOf<FfiAudioClipAnalysisProgress>(nameof(FfiAudioClipAnalysisProgress.State)).ToInt32()
        );
        Assert.Equal(
            24,
            Marshal.OffsetOf<FfiAudioClipAnalysisProgress>(nameof(FfiAudioClipAnalysisProgress.Peak)).ToInt32()
        );
        Assert.Throws<ArgumentNullException>(() => AudioClipAnalysis.Create(null!, analysisMemory));
        using var clip = AudioClipAsset.Generated(AudioWaveform.Sine, 440, 0.01);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            AudioClipAnalysis.Create(
                clip.Asset,
                analysisMemory,
                new AudioClipAnalysisOptions { Envelope = new AudioEnvelopeOptions { AttackMs = float.NaN } }
            )
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioClipAnalysis.Create(
                clip.Asset,
                analysisMemory,
                new AudioClipAnalysisOptions { Spectrum = new AudioSpectrumOptions { WindowSize = -1 } }
            )
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            AudioClipAnalysis.Create(
                clip.Asset,
                analysisMemory,
                new AudioClipAnalysisOptions { Spectrum = new AudioSpectrumOptions { MaxHz = -1f } }
            )
        );
        using var noTaps = AudioClipAnalysis.Create(
            clip.Asset,
            analysisMemory,
            new AudioClipAnalysisOptions { Loudness = false }
        );
        noTaps.Step();
        Assert.Null(noTaps.Loudness);
        Assert.Null(noTaps.Envelope);
        Assert.Null(noTaps.Onset);
        Assert.False(noTaps.ReadSpectrum(new AudioSpectrumSnapshot()));
        Assert.False(noTaps.ReadConstantQ(new AudioConstantQSnapshot()));
    }

    [Fact]
    public async Task BudgetRejectsAdmissionBeforePublishingAndTheJobRetainsItsBudget()
    {
        using var memory = AudioMemory.Create();
        using var clip = AudioClipAsset.Buffered([0.25f, -0.25f], 48_000, 1);
        memory.SetLimit(0, AudioMemoryCategory.Analysis);
        AudioExceptionTests.Refused(AudioError.MemoryBudget, () => AudioClipAnalysis.Create(clip.Asset, memory));
        Assert.Equal(0UL, memory.Usage().ReservedBytes);
        memory.SetLimit(ulong.MaxValue, AudioMemoryCategory.Analysis);
        using var analysis = await Task.Run(() => AudioClipAnalysis.Create(clip.Asset, memory));
        Assert.Equal(8UL, memory.Samples.PcmBytes);
        Assert.True(memory.Usage(AudioMemoryCategory.Analysis).ReservedBytes > 0);
        clip.Dispose();
        memory.Dispose();
        var progress = await Task.Run(() => analysis.Step(2));
        Assert.Equal(AudioClipAnalysisState.Finished, progress.State);
        Assert.Equal(0.25f, progress.Rms);
    }
}
