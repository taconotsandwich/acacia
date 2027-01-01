using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioSourceGraphCompositionTests
{
    private static AudioSourceGraphDefinition Gain() =>
        new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.Input("audio", new AudioGraphSignal.Audio(1)))
            .Node(2, AudioSourceGraphNode.Input("gain", new AudioGraphSignal.Float(), new AudioGraphValue.Float(1f)))
            .Node(3, AudioSourceGraphNode.Gain(1))
            .Connect(new(1, "out"), new(3, "audio"))
            .Connect(new(2, "out"), new(3, "gain"))
            .Output("audio", new(3, "audio"));

    [Fact]
    public void SubgraphsComposeThroughNativeValidatorAndRoundTrip()
    {
        using var memory = AudioMemory.Create();
        var child = Gain();
        byte[] original = child.ToRuntimeBytes();
        var parent = new AudioSourceGraphDefinition().Node(1, AudioSourceGraphNode.Oscillator());
        var first = parent.Compose(
            "first",
            child,
            new Dictionary<string, AudioGraphPin> { ["audio"] = new(1, "audio") },
            new Dictionary<string, AudioGraphValue> { ["gain"] = new AudioGraphValue.Float(0.5f) }
        );
        Assert.Equal("first.gain", first.Inputs["gain"]);
        var second = parent.Compose(
            "second",
            child,
            new Dictionary<string, AudioGraphPin> { ["audio"] = first.Outputs["audio"] }
        );
        parent.Output("audio", second.Outputs["audio"]);
        Assert.Equal(5, parent.Validate(48000).Nodes.Count);
        Assert.Equal(2, parent.Validate().Inputs.Count);
        Assert.NotEqual(first.Nodes[3], second.Nodes[3]);
        Assert.Equal(original, child.ToRuntimeBytes());
        byte[] bytes = parent.ToRuntimeBytes();
        Assert.Equal(bytes, AudioSourceGraphDefinition.FromRuntimeBytes(bytes).ToRuntimeBytes());
        using var program = parent.Prepare(memory, 48000);
        Assert.Equal(5, program.Layout.Nodes.Count);
    }

    [Fact]
    public void InvalidCompositionPreservesParentAndPresetCopiesDefinition()
    {
        using var memory = AudioMemory.Create();
        var parent = new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.Oscillator())
            .Output("audio", new(1, "audio"));
        byte[] original = parent.ToRuntimeBytes();
        AudioExceptionTests.Refused<AudioError.InvalidGraph>(() => parent.Compose("bad", Gain()));
        Assert.Equal(original, parent.ToRuntimeBytes());
        var child = Gain();
        original = child.ToRuntimeBytes();
        var copy = child.WithPreset(
            new Dictionary<string, AudioGraphValue> { ["gain"] = new AudioGraphValue.Float(0.25f) }
        );
        Assert.NotEqual(original, copy.ToRuntimeBytes());
        Assert.Equal(original, child.ToRuntimeBytes());
        AudioExceptionTests.Refused<AudioError.InvalidGraph>(() =>
            child.WithPreset(new Dictionary<string, AudioGraphValue> { ["gain"] = new AudioGraphValue.Boolean(true) })
        );
        Assert.Throws<InvalidOperationException>(() =>
            child.WithPreset(
                new Dictionary<string, AudioGraphValue> { ["gain"] = new AudioGraphValue.Float(float.NaN) }
            )
        );
        AudioExceptionTests.Refused<AudioError.InvalidGraph>(() =>
            child.WithPreset(new Dictionary<string, AudioGraphValue> { ["missing"] = new AudioGraphValue.Float(1f) })
        );
    }
}
