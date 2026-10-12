using Xunit;

namespace Acacia.Engine.Tests;

public class AudioSourceGraphTests
{
    [Fact]
    public void EffectNodesRejectBusDetectorRoutesInsteadOfDiscardingThem()
    {
        var preset = new AudioEffectPreset(AudioEffectType.MultibandDynamics) { Sidechain = AudioBusId.Master };
        Assert.Throws<ArgumentException>(() => AudioSourceGraphNode.Effect(preset, 2));
        Assert.NotNull(AudioSourceGraphNode.Effect(preset with { Sidechain = null }, 2));
    }

    [Theory]
    [InlineData(3)]
    [InlineData(12)]
    [InlineData(64)]
    public void WidePinsAndDelayBudgetsRoundTripThroughNativeValidation(int channels)
    {
        var signal = AudioGraphSignal.Audio((ushort)channels);
        var graph = new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.Input("source", signal))
            .Node(2, AudioSourceGraphNode.Gain((ushort)channels, 0.5f))
            .Node(3, AudioSourceGraphNode.Delay(signal, 3))
            .Connect(new(1, "out"), new(2, "audio"))
            .Connect(new(2, "audio"), new(3, "in"))
            .Output("audio", new(3, "out"));
        var layout = graph.Validate(48_000);
        Assert.Equal(signal, Assert.Single(layout.Inputs).Signal);
        Assert.Equal(signal, Assert.Single(layout.Outputs).Signal);
        Assert.Equal(3 * channels, layout.DelaySamples);
        var restored = AudioSourceGraphDefinition.FromRuntimeBytes(graph.ToRuntimeBytes());
        Assert.Equal(layout.DelaySamples, restored.Validate().DelaySamples);
        Assert.Equal(graph.ToRuntimeBytes(), restored.ToRuntimeBytes());
        var invalid = new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.Input("source", AudioGraphSignal.Audio(65)))
            .Output("audio", new(1, "out"));
        Assert.Contains("1..=64", Assert.Throws<InvalidOperationException>(() => invalid.Validate()).Message);
    }

    private static AudioSourceGraphDefinition Tone() => new AudioSourceGraphDefinition()
        .Node(5, AudioSourceGraphNode.Input("frequency", AudioGraphSignal.Float, new AudioGraphValue(440f)))
        .Node(8, AudioSourceGraphNode.Oscillator())
        .Node(9, AudioSourceGraphNode.Effect(new AudioEffectPreset(AudioEffectType.Gain) {
            Parameters = new[] { new AudioEffectParameter(0, -6f) },
        }, 1))
        .Connect(new(5, "out"), new(8, "frequency"))
        .Connect(new(8, "audio"), new(9, "audio"))
        .Output("audio", new(9, "audio"));

    [Fact]
    public void DefinitionAndAssetRoundTripThroughRust()
    {
        var graph = Tone();
        var layout = graph.Validate(48000);
        Assert.Equal(new uint[] { 5, 8, 9 }, layout.ExecutionOrder);
        Assert.Equal(AudioGraphSignal.Float, Assert.Single(layout.Inputs).Signal);
        Assert.Equal(AudioGraphSignal.Audio(1), Assert.Single(layout.Outputs).Signal);
        Assert.Contains(layout.Nodes[2].Inputs, pin => pin.Name == "param_0" && pin.Signal == AudioGraphSignal.Float);
        var decoded = AudioSourceGraphDefinition.FromRuntimeBytes(graph.ToRuntimeBytes());
        Assert.Equal(graph.Validate().ExecutionOrder, decoded.Validate().ExecutionOrder);
        Assert.Equal(graph.ToRuntimeBytes(), decoded.ToRuntimeBytes());
        using var asset = decoded.ToAsset();
        Assert.Equal(graph.Validate().ExecutionOrder, asset.Asset.Definition.Validate().ExecutionOrder);
        decoded.Node(12, AudioSourceGraphNode.OnStart());
        Assert.Equal(4, decoded.Validate().Nodes.Count);
        Assert.Equal(3, asset.Asset.Definition.Validate().Nodes.Count);
    }

    [Fact]
    public void NativeValidatorReportsTypeAndCycleErrors()
    {
        var badType = Tone().Connect(new(8, "audio"), new(9, "param_0"));
        string error = Assert.Throws<InvalidOperationException>(() => badType.Validate()).Message;
        Assert.Contains("node 9 pin 'param_0'", error);
        Assert.Contains("expected Float", error);
        var graph = new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.Math(AudioGraphMath.Add))
            .Node(2, AudioSourceGraphNode.Constant(new AudioGraphValue(1f)))
            .Connect(new(1, "out"), new(1, "a"))
            .Connect(new(2, "out"), new(1, "b"))
            .Output("value", new(1, "out"));
        Assert.Contains("zero-delay cycle", Assert.Throws<InvalidOperationException>(() => graph.Validate()).Message);
        Assert.Throws<InvalidOperationException>(() => Tone().Validate(800));
    }

    [Fact]
    public void ClipAndGranularBindingsAreCheckedBeforePlayback()
    {
        using var clip = AudioClipAsset.Generated(AudioWaveform.Sine, 440, 0.01);
        foreach (var node in new[] { AudioSourceGraphNode.Clip("sample", 1), AudioSourceGraphNode.Granular("sample") })
        {
            var graph = new AudioSourceGraphDefinition().Node(1, node).Output("audio", new(1, "audio"));
            Assert.Contains("missing", Assert.Throws<InvalidOperationException>(() => graph.Validate(48000)).Message);
            Assert.Equal(new uint[] { 1 }, graph.Validate(48000, new Dictionary<string, AudioClipAsset> { ["sample"] = clip.Asset }).ExecutionOrder);
        }
        var stereo = new AudioSourceGraphDefinition().Node(1, AudioSourceGraphNode.Clip("sample", 2)).Output("audio", new(1, "audio"));
        Assert.Contains("channels", Assert.Throws<InvalidOperationException>(() => stereo.Validate(48000,
            new Dictionary<string, AudioClipAsset> { ["sample"] = clip.Asset })).Message);
    }

    [Fact]
    public void TypedControlsAndDelayedFeedbackUseCommonDefinitions()
    {
        var graph = new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.Constant(new AudioGraphValue(42)))
            .Node(2, AudioSourceGraphNode.Constant(new AudioGraphValue(true)))
            .Node(3, AudioSourceGraphNode.Interval(0.5f))
            .Node(4, AudioSourceGraphNode.SampleHold(new AudioGraphValue(0)))
            .Node(5, AudioSourceGraphNode.Delay(AudioGraphSignal.Integer, 1))
            .Node(6, AudioSourceGraphNode.Select(AudioGraphSignal.Integer))
            .Connect(new(1, "out"), new(4, "value"))
            .Connect(new(3, "out"), new(4, "trigger"))
            .Connect(new(6, "out"), new(5, "in"))
            .Connect(new(2, "out"), new(6, "condition"))
            .Connect(new(4, "out"), new(6, "a"))
            .Connect(new(5, "out"), new(6, "b"))
            .Output("value", new(6, "out"));
        Assert.Equal(6, graph.Validate().Nodes.Count);
        Assert.Equal(1, graph.Validate().DelaySamples);
        Assert.Equal(graph.Validate().ExecutionOrder, AudioSourceGraphDefinition.FromRuntimeBytes(graph.ToRuntimeBytes()).Validate().ExecutionOrder);
    }
}
