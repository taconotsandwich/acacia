using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioSourceGraphPlaybackTests
{
    [Fact]
    public async Task PreparationUsesOwnedBudgetOnWorkerAndSurvivesHandleDisposal()
    {
        using var memory = AudioMemory.Create();
        var definition = new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.Oscillator())
            .Output("audio", new(1, "audio"));
        memory.SetLimit(0, AudioMemoryCategory.Dsp);
        AudioExceptionTests.Refused<AudioError.MemoryBudget>(() => definition.Prepare(memory, 48000));
        Assert.Equal(0ul, memory.Usage().ReservedBytes);
        memory.SetLimit(ulong.MaxValue, AudioMemoryCategory.Dsp);
        using var graph = await Task.Run(() => definition.Prepare(memory, 48000));
        var usage = memory.Usage(AudioMemoryCategory.Dsp);
        Assert.True(usage.ReservedBytes > 0);
        Assert.True(usage.PeakBytes > usage.ReservedBytes);
        graph.Dispose();
        Assert.Equal(0ul, memory.Usage().ReservedBytes);
        using var retained = definition.Prepare(memory, 48000);
        memory.Dispose();
        Assert.Equal(48000u, retained.SampleRate);
        Assert.Throws<ObjectDisposedException>(() => definition.Prepare(memory, 48000));
        retained.Dispose();
    }

    private static AudioSourceGraphDefinition Definition() =>
        new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.Clip("tone", 1))
            .Node(2, AudioSourceGraphNode.Input("gain", new AudioGraphSignal.Float(), new AudioGraphValue.Float(0.5f)))
            .Node(3, AudioSourceGraphNode.Gain(1))
            .Connect(new(1, "audio"), new(3, "audio"))
            .Connect(new(2, "out"), new(3, "gain"))
            .Output("audio", new(3, "audio"))
            .Output("finished", new(1, "finished"));

    [Fact]
    public void PreparationRetainsClipsAndExposesTheCompiledInterface()
    {
        using var memory = AudioMemory.Create();
        using var clip = RuntimeAudioClip.Generated(AudioWaveform.Sine, 440, 0.01, 48000);
        var clips = new Dictionary<string, AudioClipAsset> { ["tone"] = clip.Asset };
        var limits = new AudioSourceGraphOptions { TailSeconds = 0.25f, ControlCapacity = 16 };
        using var graph = Definition().Prepare(memory, 48000, limits, clips);
        clip.Dispose();
        Assert.Equal(48000u, graph.SampleRate);
        Assert.Equal(limits, graph.Options);
        Assert.Equal("gain", Assert.Single(graph.Layout.Inputs).Name);
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            Audio.Audio.Play(graph, new AudioPlayOptions { Looping = true })
        );
        // No AudioState is installed by this managed fixture; preparation is
        // deliberately independent of a world and playback requires one.
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.Play(graph));
        graph.Dispose();
        Assert.Throws<ObjectDisposedException>(() => Audio.Audio.Play(graph));
        graph.Dispose();
    }

    [Fact]
    public void PreparationRejectsMissingAssetsAndBadLimitsAndPlaybackOutputs()
    {
        using var memory = AudioMemory.Create();
        AudioExceptionTests.Refused<AudioError.InvalidGraph>(() => Definition().Prepare(memory, 48000));
        AudioExceptionTests.Refused<AudioError.InvalidGraph>(() => Definition().Prepare(memory, 0));
        AudioExceptionTests.Refused<AudioError.InvalidGraph>(() =>
            Definition().Prepare(memory, 48000, new() { ControlCapacity = 0 })
        );
        AudioExceptionTests.Refused<AudioError.InvalidGraph>(() =>
            Definition().Prepare(memory, 48000, new() { TailSeconds = float.NaN })
        );
        var scalar = new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.Constant(new AudioGraphValue.Float(1f)))
            .Output("audio", new(1, "out"));
        AudioExceptionTests.Refused<AudioError.InvalidGraph>(() => scalar.Prepare(memory, 48000));
        var voice = new AudioVoice(999);
        Assert.Throws<InvalidOperationException>(() => voice.TriggerGraph("play", 123));
        Assert.Throws<InvalidOperationException>(() => voice.SetGraphValue("gain", new AudioGraphValue.Float(1f), 123));
        Assert.Throws<InvalidOperationException>(() =>
            voice.SetGraphValue("count", new AudioGraphValue.Integer(1), 123)
        );
        Assert.Throws<InvalidOperationException>(() =>
            voice.SetGraphValue("enabled", new AudioGraphValue.Boolean(true), 123)
        );
    }

    [Fact]
    public void ReplacementValidatesArgumentsAndPreparedProgramLifetime()
    {
        using var memory = AudioMemory.Create();
        using var graph = new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.Oscillator())
            .Output("audio", new(1, "audio"))
            .Prepare(memory, 48000);
        var voice = new AudioVoice(999);
        Assert.Throws<ArgumentNullException>(() => voice.ReplaceGraph(null!));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            voice.ReplaceGraph(graph, 0, new AudioFade { Seconds = float.NaN })
        );
        Assert.Throws<InvalidOperationException>(() => voice.ReplaceGraph(graph));
        Assert.Throws<InvalidOperationException>(() => voice.GraphReplacementState);
        graph.Dispose();
        Assert.Throws<ObjectDisposedException>(() => voice.ReplaceGraph(graph));
    }
}
