using Xunit;

namespace Acacia.Engine.Tests;

public class AudioSourceGraphPlaybackTests
{
    private static AudioSourceGraphDefinition Definition() => new AudioSourceGraphDefinition()
        .Node(1, AudioSourceGraphNode.Clip("tone", 1))
        .Node(2, AudioSourceGraphNode.Input("gain", AudioGraphSignal.Float, new AudioGraphValue(0.5f)))
        .Node(3, AudioSourceGraphNode.Gain(1))
        .Connect(new(1, "audio"), new(3, "audio"))
        .Connect(new(2, "out"), new(3, "gain"))
        .Output("audio", new(3, "audio"))
        .Output("finished", new(1, "finished"));

    [Fact]
    public void PreparationRetainsClipsAndExposesTheCompiledInterface()
    {
        using var clip = AudioClipAsset.Generated(AudioWaveform.Sine, 440, 0.01, 48000);
        var clips = new Dictionary<string, AudioClipAsset> { ["tone"] = clip.Asset };
        var limits = new AudioSourceGraphOptions { TailSeconds = 0.25f, ControlCapacity = 16 };
        using var graph = Definition().Prepare(48000, limits, clips);
        clip.Dispose();
        Assert.Equal(48000u, graph.SampleRate);
        Assert.Equal(limits, graph.Options);
        Assert.Equal("gain", Assert.Single(graph.Layout.Inputs).Name);
        // No AudioState is installed by this managed fixture; preparation is
        // deliberately independent of a world and playback requires one.
        Assert.Throws<InvalidOperationException>(() => Audio.Play(graph));
        graph.Dispose();
        Assert.Throws<ObjectDisposedException>(() => Audio.Play(graph));
        graph.Dispose();
    }

    [Fact]
    public void PreparationRejectsMissingAssetsAndBadLimitsAndPlaybackOutputs()
    {
        Assert.Throws<InvalidOperationException>(() => Definition().Prepare(48000));
        Assert.Throws<ArgumentOutOfRangeException>(() => Definition().Prepare(0));
        Assert.Throws<ArgumentOutOfRangeException>(() => Definition().Prepare(48000, new() { ControlCapacity = 0 }));
        Assert.Throws<ArgumentOutOfRangeException>(() => Definition().Prepare(48000, new() { TailSeconds = float.NaN }));
        var scalar = new AudioSourceGraphDefinition().Node(1, AudioSourceGraphNode.Constant(new AudioGraphValue(1f))).Output("audio", new(1, "out"));
        Assert.Throws<InvalidOperationException>(() => scalar.Prepare(48000));
        var voice = new AudioVoice(999);
        Assert.Throws<InvalidOperationException>(() => voice.TriggerGraph("play", 123));
        Assert.Throws<InvalidOperationException>(() => voice.SetGraphValue("gain", new AudioGraphValue(1f), 123));
        Assert.Throws<InvalidOperationException>(() => voice.SetGraphValue("count", new AudioGraphValue(1), 123));
        Assert.Throws<InvalidOperationException>(() => voice.SetGraphValue("enabled", new AudioGraphValue(true), 123));
    }

    [Fact]
    public void ReplacementValidatesArgumentsAndPreparedProgramLifetime()
    {
        using var graph = new AudioSourceGraphDefinition().Node(1, AudioSourceGraphNode.Oscillator()).Output("audio", new(1, "audio")).Prepare(48000);
        var voice = new AudioVoice(999);
        Assert.Throws<ArgumentNullException>(() => voice.ReplaceGraph(null!));
        Assert.Throws<ArgumentOutOfRangeException>(() => voice.ReplaceGraph(graph, 0, new AudioFade { Seconds = float.NaN }));
        Assert.Throws<InvalidOperationException>(() => voice.ReplaceGraph(graph));
        Assert.Throws<InvalidOperationException>(() => voice.GraphReplacementState);
        graph.Dispose();
        Assert.Throws<ObjectDisposedException>(() => voice.ReplaceGraph(graph));
    }
}
