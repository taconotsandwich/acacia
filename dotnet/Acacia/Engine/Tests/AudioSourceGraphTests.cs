using Acacia.Engine.Audio;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioSourceGraphTests
{
    [Fact]
    public void EffectNodesRejectBusDetectorRoutesInsteadOfDiscardingThem()
    {
        var preset = new AudioEffectPreset(AudioEffectKind.MultibandDynamics) { Sidechain = AudioBusId.Master };
        Assert.Equal(
            "bus detector input requires a voice or bus effect chain",
            AudioExceptionTests.Refused<AudioError.InvalidGraph>(() => AudioSourceGraphNode.Effect(preset, 2)).Message
        );
        Assert.NotNull(AudioSourceGraphNode.Effect(preset with { Sidechain = null }, 2));
        var nonFinite = new AudioEffectPreset(AudioEffectKind.Gain)
        {
            Parameters = new[] { new AudioEffectParameter(0, float.NaN) },
        };
        AudioExceptionTests.Refused<AudioError.InvalidGraph>(() => AudioSourceGraphNode.Effect(nonFinite, 1));
    }

    [Theory]
    [InlineData(3)]
    [InlineData(12)]
    [InlineData(64)]
    public void WidePinsAndDelayBudgetsRoundTripThroughNativeValidation(int channels)
    {
        var signal = new AudioGraphSignal.Audio((ushort)channels);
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
            .Node(1, AudioSourceGraphNode.Input("source", new AudioGraphSignal.Audio(65)))
            .Output("audio", new(1, "out"));
        Assert.Contains(
            "1..=64",
            AudioExceptionTests.Refused<AudioError.InvalidGraph>(() => invalid.Validate()).Message
        );
    }

    private static AudioSourceGraphDefinition Blowing(AudioSourceGraphNode wind) =>
        new AudioSourceGraphDefinition().Node(1, wind).Output("audio", new(1, "audio"));

    private static AudioSourceGraphDefinition Struck(AudioSourceGraphNode modal) =>
        new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.OnStart())
            .Node(2, modal)
            .Connect(new(1, "out"), new(2, "strike"))
            .Output("audio", new(2, "audio"));

    /// <summary>What Rust holds after parsing, written back by Rust.</summary>
    private static byte[] ThroughRust(AudioSourceGraphDefinition graph)
    {
        using var asset = graph.ToAsset();
        return asset.Asset.Definition.ToRuntimeBytes();
    }

    /// <summary>The same graph with an empty options table, so Rust fills in its own defaults.</summary>
    private static AudioSourceGraphDefinition WithEmptyOptions(AudioSourceGraphDefinition graph, uint node)
    {
        var value = BinaryValueReader.DecodeTable(graph.ToRuntimeBytes());
        var nodes = (List<object>)value["nodes"];
        var entry = nodes.Cast<Dictionary<string, object>>().Single(item => Convert.ToUInt32(item["id"]) == node);
        ((Dictionary<string, object>)entry["kind"])["options"] = new Dictionary<string, object>();
        return AudioSourceGraphDefinition.FromRuntimeBytes(BinaryValueWriter.EncodeTable(value));
    }

    [Fact]
    public void WindBuilderRoundTripsThroughRust()
    {
        var graph = Blowing(
            AudioSourceGraphNode.Wind(
                new AudioWindOptions
                {
                    Seed = 7,
                    Speed = 0.25f,
                    Intensity = 0.5f,
                    LowHz = 150f,
                    HighHz = 3000f,
                    Q = 2f,
                    Turbulence = 0.125f,
                }
            )
        );
        var layout = graph.Validate(48_000);
        Assert.Equal(new AudioGraphSignal.Audio(1), Assert.Single(layout.Outputs).Signal);
        Assert.Contains(layout.Nodes[0].Inputs, pin =>
            pin.Name == "speed" && pin.Signal == new AudioGraphSignal.Float()
        );
        Assert.Contains(layout.Nodes[0].Inputs, pin =>
            pin.Name == "intensity" && pin.Signal == new AudioGraphSignal.Float()
        );
        var restored = AudioSourceGraphDefinition.FromRuntimeBytes(graph.ToRuntimeBytes());
        Assert.Equal(graph.ToRuntimeBytes(), restored.ToRuntimeBytes());
        byte[] kept = ThroughRust(graph);
        Assert.Equal(kept, ThroughRust(AudioSourceGraphDefinition.FromRuntimeBytes(kept)));
        Assert.NotEqual(kept, ThroughRust(Blowing(AudioSourceGraphNode.Wind())));
    }

    [Theory]
    [InlineData((int)AudioModalMaterial.Metal)]
    [InlineData((int)AudioModalMaterial.Wood)]
    [InlineData((int)AudioModalMaterial.Glass)]
    [InlineData((int)AudioModalMaterial.Stone)]
    public void ModalBuilderRoundTripsEachMaterialThroughRust(int material)
    {
        var graph = Struck(
            AudioSourceGraphNode.Modal(
                new AudioModalOptions { Material = (AudioModalMaterial)material, FundamentalHz = 220f }
            )
        );
        var layout = graph.Validate(48_000);
        Assert.Equal(new AudioGraphSignal.Audio(1), Assert.Single(layout.Outputs).Signal);
        Assert.Contains(layout.Nodes[1].Inputs, pin =>
            pin.Name == "velocity" && pin.Signal == new AudioGraphSignal.Float()
        );
        Assert.Contains(layout.Nodes[1].Inputs, pin =>
            pin.Name == "strike" && pin.Signal == new AudioGraphSignal.Trigger()
        );
        Assert.Contains(layout.Nodes[1].Outputs, pin =>
            pin.Name == "finished" && pin.Signal == new AudioGraphSignal.Trigger()
        );
        var restored = AudioSourceGraphDefinition.FromRuntimeBytes(graph.ToRuntimeBytes());
        Assert.Equal(graph.ToRuntimeBytes(), restored.ToRuntimeBytes());
        byte[] kept = ThroughRust(graph);
        Assert.Equal(kept, ThroughRust(AudioSourceGraphDefinition.FromRuntimeBytes(kept)));
    }

    [Fact]
    public void ModalMaterialsAndExplicitModesReachRust()
    {
        byte[] metal = ThroughRust(
            Struck(AudioSourceGraphNode.Modal(new AudioModalOptions { Material = AudioModalMaterial.Metal }))
        );
        byte[] wood = ThroughRust(
            Struck(AudioSourceGraphNode.Modal(new AudioModalOptions { Material = AudioModalMaterial.Wood }))
        );
        Assert.NotEqual(metal, wood);
        var modes = new AudioModalMode[] { new(440f, 0.5f, 1f), new(880f, 0.25f, 0.5f) };
        byte[] explicitModes = ThroughRust(Struck(AudioSourceGraphNode.Modal(new AudioModalOptions { Modes = modes })));
        Assert.NotEqual(metal, explicitModes);
        byte[] empty = ThroughRust(
            Struck(AudioSourceGraphNode.Modal(new AudioModalOptions { Modes = Array.Empty<AudioModalMode>() }))
        );
        Assert.Equal(metal, empty);
    }

    [Fact]
    public void WindAndModalDefaultsMatchTheNativeOnes()
    {
        var wind = Blowing(AudioSourceGraphNode.Wind());
        Assert.Equal(ThroughRust(WithEmptyOptions(wind, 1)), ThroughRust(wind));
        var modal = Struck(AudioSourceGraphNode.Modal());
        Assert.Equal(ThroughRust(WithEmptyOptions(modal, 2)), ThroughRust(modal));
    }

    [Theory]
    [MemberData(nameof(RefusedWindAndModalOptions))]
    public void WindAndModalOptionsAreJudgedByTheNativeValidator(AudioSourceGraphDefinition graph, string field)
    {
        string error = AudioExceptionTests.Refused<AudioError.InvalidGraph>(() => graph.Validate()).Message;
        Assert.Contains(field, error);
    }

    public static TheoryData<AudioSourceGraphDefinition, string> RefusedWindAndModalOptions() =>
        new()
        {
            { Blowing(AudioSourceGraphNode.Wind(new AudioWindOptions { Speed = 2f })), "speed" },
            { Blowing(AudioSourceGraphNode.Wind(new AudioWindOptions { LowHz = 5000f, HighHz = 100f })), "high_hz" },
            { Struck(AudioSourceGraphNode.Modal(new AudioModalOptions { FundamentalHz = -1f })), "fundamental_hz" },
            {
                Struck(
                    AudioSourceGraphNode.Modal(
                        new AudioModalOptions { Modes = new AudioModalMode[] { new(440f, 0f, 1f) } }
                    )
                ),
                "decay"
            },
        };

    [Fact]
    public void ModalBuilderRefusesAnUndefinedMaterial()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioSourceGraphNode.Modal(new AudioModalOptions { Material = (AudioModalMaterial)99 })
        );
    }

    [Fact]
    public void ModalNeedsSomethingToStrikeIt()
    {
        var graph = Blowing(AudioSourceGraphNode.Modal());
        Assert.Contains("strike", AudioExceptionTests.Refused<AudioError.InvalidGraph>(() => graph.Validate()).Message);
    }

    private static AudioSourceGraphDefinition Tone() =>
        new AudioSourceGraphDefinition()
            .Node(
                5,
                AudioSourceGraphNode.Input("frequency", new AudioGraphSignal.Float(), new AudioGraphValue.Float(440f))
            )
            .Node(8, AudioSourceGraphNode.Oscillator())
            .Node(
                9,
                AudioSourceGraphNode.Effect(
                    new AudioEffectPreset(AudioEffectKind.Gain)
                    {
                        Parameters = new[] { new AudioEffectParameter(0, -6f) },
                    },
                    1
                )
            )
            .Connect(new(5, "out"), new(8, "frequency"))
            .Connect(new(8, "audio"), new(9, "audio"))
            .Output("audio", new(9, "audio"));

    [Fact]
    public void DefinitionAndAssetRoundTripThroughRust()
    {
        var graph = Tone();
        var layout = graph.Validate(48000);
        Assert.Equal(new uint[] { 5, 8, 9 }, layout.ExecutionOrder);
        Assert.Equal(new AudioGraphSignal.Float(), Assert.Single(layout.Inputs).Signal);
        Assert.Equal(new AudioGraphSignal.Audio(1), Assert.Single(layout.Outputs).Signal);
        Assert.Contains(layout.Nodes[2].Inputs, pin =>
            pin.Name == "param_0" && pin.Signal == new AudioGraphSignal.Float()
        );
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
        string error = AudioExceptionTests.Refused<AudioError.InvalidGraph>(() => badType.Validate()).Message;
        Assert.Contains("node 9 pin 'param_0'", error);
        Assert.Contains("expected Float", error);
        var graph = new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.Math(AudioGraphMath.Add))
            .Node(2, AudioSourceGraphNode.Constant(new AudioGraphValue.Float(1f)))
            .Connect(new(1, "out"), new(1, "a"))
            .Connect(new(2, "out"), new(1, "b"))
            .Output("value", new(1, "out"));
        Assert.Contains(
            "zero-delay cycle",
            AudioExceptionTests.Refused<AudioError.InvalidGraph>(() => graph.Validate()).Message
        );
        AudioExceptionTests.Refused<AudioError.InvalidGraph>(() => Tone().Validate(800));
        Assert.Equal(
            "frequency must be finite and positive",
            AudioExceptionTests
                .Refused<AudioError.InvalidGraph>(() => AudioSourceGraphNode.Oscillator(new() { Frequency = 0 }))
                .Message
        );
    }

    [Fact]
    public void ClipAndGranularBindingsAreCheckedBeforePlayback()
    {
        using var clip = RuntimeAudioClip.Generated(AudioWaveform.Sine, 440, 0.01);
        foreach (var node in new[] { AudioSourceGraphNode.Clip("sample", 1), AudioSourceGraphNode.Granular("sample") })
        {
            var graph = new AudioSourceGraphDefinition().Node(1, node).Output("audio", new(1, "audio"));
            Assert.Contains(
                "missing",
                AudioExceptionTests.Refused<AudioError.InvalidGraph>(() => graph.Validate(48000)).Message
            );
            Assert.Equal(
                new uint[] { 1 },
                graph.Validate(48000, new Dictionary<string, AudioClipAsset> { ["sample"] = clip.Asset }).ExecutionOrder
            );
        }
        var stereo = new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.Clip("sample", 2))
            .Output("audio", new(1, "audio"));
        Assert.Contains(
            "channels",
            AudioExceptionTests
                .Refused<AudioError.InvalidGraph>(() =>
                    stereo.Validate(48000, new Dictionary<string, AudioClipAsset> { ["sample"] = clip.Asset })
                )
                .Message
        );
        var noGrains = new AudioGranularOptions { MaxGrains = 0 };
        Assert.Equal(
            "invalid audio parameter max_grains: must be in 1..=1024",
            AudioExceptionTests
                .Refused<AudioError.InvalidGraph>(() => AudioSourceGraphNode.Granular("sample", noGrains))
                .Message
        );
    }

    [Fact]
    public void TypedControlsAndDelayedFeedbackUseCommonDefinitions()
    {
        var graph = new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.Constant(new AudioGraphValue.Integer(42)))
            .Node(2, AudioSourceGraphNode.Constant(new AudioGraphValue.Boolean(true)))
            .Node(3, AudioSourceGraphNode.Interval(0.5f))
            .Node(4, AudioSourceGraphNode.SampleHold(new AudioGraphValue.Integer(0)))
            .Node(5, AudioSourceGraphNode.Delay(new AudioGraphSignal.Integer(), 1))
            .Node(6, AudioSourceGraphNode.Select(new AudioGraphSignal.Integer()))
            .Connect(new(1, "out"), new(4, "value"))
            .Connect(new(3, "out"), new(4, "trigger"))
            .Connect(new(6, "out"), new(5, "in"))
            .Connect(new(2, "out"), new(6, "condition"))
            .Connect(new(4, "out"), new(6, "a"))
            .Connect(new(5, "out"), new(6, "b"))
            .Output("value", new(6, "out"));
        Assert.Equal(6, graph.Validate().Nodes.Count);
        Assert.Equal(1, graph.Validate().DelaySamples);
        Assert.Equal(
            graph.Validate().ExecutionOrder,
            AudioSourceGraphDefinition.FromRuntimeBytes(graph.ToRuntimeBytes()).Validate().ExecutionOrder
        );
    }
}
