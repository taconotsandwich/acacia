using System.Text.Json;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioLiveUpdateTests
{
    private static JsonDocument Fixture() =>
        JsonDocument.Parse(
            File.ReadAllBytes(Path.Combine(AppContext.BaseDirectory, "Fixtures", "audio-live-update.json"))
        );

    [Fact]
    public void ManagedEditsMatchEveryRustEditIncludingTypedValuesAndFullWidthClocks()
    {
        if (System.Environment.GetEnvironmentVariable("ACACIA_AUDIO_LIVE_REQUIRE_NO_REFLECTION") == "1")
            Assert.False(JsonSerializer.IsReflectionEnabledByDefault);
        var effect = new AudioEffect(
            new FfiAudioEffectHandle
            {
                TargetKind = 1,
                TargetId = 7,
                Slot = 1,
                Generation = ulong.MaxValue,
            }
        );
        var fade = AudioFade.SCurve(0.5f);
        using var config = JsonDocument.Parse("{\"type\":\"Gain\",\"gain_db\":-6}");
        AudioLiveEdit[] edits =
        [
            new AudioLiveEdit.MasterVolume(0.5f),
            new AudioLiveEdit.ClockPause(true),
            new AudioLiveEdit.VoiceVolume(new AudioVoiceId(7), 0.5f, fade),
            new AudioLiveEdit.VoiceRate(new AudioVoiceId(7), 2),
            new AudioLiveEdit.VoicePan(new AudioVoiceId(7), -0.5f),
            new AudioLiveEdit.VoicePause(new AudioVoiceId(7), true),
            new AudioLiveEdit.VoiceStop(new AudioVoiceId(7), fade),
            new AudioLiveEdit.VoiceSeek(new AudioVoiceId(7), 0.5f),
            new AudioLiveEdit.VoiceLoop(new AudioVoiceId(7), true),
            new AudioLiveEdit.VoiceKeyOff(new AudioVoiceId(7)),
            new AudioLiveEdit.BusVolume(0, 0.5f, fade),
            new AudioLiveEdit.BusMute(0, true),
            new AudioLiveEdit.BusSolo(0, true),
            new AudioLiveEdit.BusPause(0, true),
            new AudioLiveEdit.BusSend(0, 1, 0.5f, AudioSendTap.PreFader),
            new AudioLiveEdit.VcaVolume(new AudioVcaId(2), 0.5f, fade),
            new AudioLiveEdit.EffectParameter(effect, 0, new AudioEffectParameterValue.Float(0.5f)),
            new AudioLiveEdit.EffectParameter(effect, 1, new AudioEffectParameterValue.Integer(3)),
            new AudioLiveEdit.EffectParameter(effect, 2, new AudioEffectParameterValue.Boolean(true)),
            new AudioLiveEdit.EffectParameter(effect, 3, new AudioEffectParameterValue.Data(new byte[] { 8, 9 })),
            new AudioLiveEdit.EffectBypass(effect, true),
            new AudioLiveEdit.EffectMove(effect, 2),
            new AudioLiveEdit.EffectRemove(effect),
            new AudioLiveEdit.EffectAdd(new AudioEffectTargetKind.Bus(AudioBusId.Master), config.RootElement),
            new AudioLiveEdit.EventStart(5, Quantization.NextBeatMultiple(3)),
            new AudioLiveEdit.EventStop(5, fade),
            new AudioLiveEdit.EventVolume(5, 0.5f),
            new AudioLiveEdit.EventRate(5, 2),
            new AudioLiveEdit.EventPause(5, true),
            new AudioLiveEdit.EventSeek(5, 0.5),
            new AudioLiveEdit.EventKeyOff(5),
            new AudioLiveEdit.EventParameter(5, "mood", 0.5f),
            new AudioLiveEdit.EventLabel(5, "mood", "café"),
            new AudioLiveEdit.GlobalParameter("mood", 0.5f),
            new AudioLiveEdit.Tempo(120),
            new AudioLiveEdit.GraphValue(
                new AudioVoiceId(7),
                ulong.MaxValue - 2,
                "value",
                new AudioGraphValue.Float(0.5f),
                ulong.MaxValue
            ),
            new AudioLiveEdit.GraphValue(
                new AudioVoiceId(7),
                ulong.MaxValue - 2,
                "value",
                new AudioGraphValue.Integer(3),
                ulong.MaxValue
            ),
            new AudioLiveEdit.GraphValue(
                new AudioVoiceId(7),
                ulong.MaxValue - 2,
                "value",
                new AudioGraphValue.Boolean(true),
                ulong.MaxValue
            ),
            new AudioLiveEdit.GraphTrigger(new AudioVoiceId(7), ulong.MaxValue - 2, "trigger", ulong.MaxValue),
            new AudioLiveEdit.GraphDefinition(
                new AudioVoiceId(7),
                ulong.MaxValue - 2,
                new AudioSourceGraphDefinition()
                    .Node(1, AudioSourceGraphNode.Clip("bank:1/café", 1, looping: true))
                    .Output("audio", new AudioGraphPin(1, "audio")),
                ulong.MaxValue,
                fade
            ),
        ];
        using var fixture = Fixture();
        var expected = fixture.RootElement.GetProperty("edits");
        Assert.Equal(edits.Length, expected.GetArrayLength());
        for (int index = 0; index < edits.Length; index++)
        {
            using var actual = JsonDocument.Parse(AudioLiveCodec.WriteEdit(edits[index]));
            Assert.True(
                JsonElement.DeepEquals(expected[index], actual.RootElement),
                $"Wire mismatch for {edits[index].GetType().Name} at {index}"
            );
        }
    }

    [Fact]
    public void DefinitionEditsOwnTheirPayloadAndEncodeWithoutNativeValidationOrReflection()
    {
        var graph = new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.Oscillator(new() { NoiseSeed = uint.MaxValue }))
            .Output("audio", new AudioGraphPin(1, "audio"));
        var edit = new AudioLiveEdit.GraphDefinition(new AudioVoiceId(7), ulong.MaxValue, graph);
        graph.Node(2, AudioSourceGraphNode.Gain(1));
        using var message = JsonDocument.Parse(AudioLiveCodec.WriteEdit(edit));
        var definition = message.RootElement.GetProperty("definition");
        Assert.Single(definition.GetProperty("nodes").EnumerateArray());
        var noiseSeed = definition
            .GetProperty("nodes")[0]
            .GetProperty("kind")
            .GetProperty("options")
            .GetProperty("noise_seed")
            .GetUInt32();
        Assert.Equal(uint.MaxValue, noiseSeed);
        AudioExceptionTests.Refused<AudioError.InvalidGraph>(() =>
            new AudioLiveEdit.GraphDefinition(new AudioVoiceId(7), 1, graph, options: new() { ControlCapacity = 0 })
        );
        Assert.Equal(
            "invalid audio parameter seconds: must be finite and non-negative",
            AudioExceptionTests
                .Refused<AudioError.InvalidParameter>(() =>
                    new AudioLiveEdit.GraphDefinition(
                        new AudioVoiceId(7),
                        1,
                        graph,
                        fade: new AudioFade { Seconds = float.NaN }
                    )
                )
                .Message
        );
    }

    [Fact]
    public void RustPayloadsDecodeSnapshotsAndCreatedEffects()
    {
        using var fixture = Fixture();
        var snapshotJson = fixture.RootElement.GetProperty("snapshot").GetRawText();
        var snapshot = AudioInspection.FromJson(System.Text.Encoding.UTF8.GetBytes(snapshotJson));
        Assert.Equal("Master", snapshot.Buses[0].Path);
        var results = fixture
            .RootElement.GetProperty("results")
            .EnumerateArray()
            .Select(value => AudioLiveCodec.ReadEditResult(System.Text.Encoding.UTF8.GetBytes(value.GetRawText())))
            .ToArray();
        Assert.Null(results[0]);
        var created = results[1]!.Value;
        Assert.Equal(ulong.MaxValue, created.RequireHandle().Generation);
        Assert.Equal(1u, created.RequireHandle().Slot);
        Assert.IsType<AudioEffectTargetKind.Voice>(created.TargetKind);
    }

    [Fact]
    public void EffectDefaultsAndQuantizationUseRuntimeShapes()
    {
        var voiceTarget = new AudioEffectTargetKind.Voice(new AudioVoiceId(7));
        var voiceAddEdit = new AudioLiveEdit.EffectAdd(voiceTarget, AudioEffectKind.Gain);
        using var voiceEdit = JsonDocument.Parse(AudioLiveCodec.WriteEdit(voiceAddEdit));
        Assert.Equal(7u, voiceEdit.RootElement.GetProperty("target").GetProperty("Voice").GetUInt32());
        var edit = new AudioLiveEdit.EffectAdd(new AudioEffectTargetKind.Bus(AudioBusId.Master), AudioEffectKind.Gain);
        Assert.Equal("Gain", edit.Config.GetProperty("type").GetString());
        var convolution = new AudioLiveEdit.EffectAdd(
            new AudioEffectTargetKind.Bus(AudioBusId.Master),
            AudioEffectKind.ConvolutionReverb
        );
        Assert.Equal("", convolution.Config.GetProperty("ir").GetString());
        using var start = JsonDocument.Parse(AudioLiveCodec.WriteEdit(new AudioLiveEdit.EventStart(1)));
        Assert.Equal("immediate", start.RootElement.GetProperty("quantization").GetProperty("type").GetString());
    }

    [Fact]
    public void InvalidEditsFailBeforeCallingNative()
    {
        Assert.Throws<InvalidOperationException>(() =>
            AudioLiveCodec.WriteEdit(new AudioLiveEdit.VoicePause(AudioVoiceId.Empty, true))
        );
        Assert.Throws<InvalidOperationException>(() =>
            AudioLiveCodec.WriteEdit(
                new AudioLiveEdit.EffectAdd(new AudioEffectTargetKind.Voice(AudioVoiceId.Empty), AudioEffectKind.Gain)
            )
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            AudioLiveCodec.WriteEdit(new AudioLiveEdit.VoiceStop(new AudioVoiceId(7), new AudioFade { Seconds = -1 }))
        );
        Assert.Throws<ArgumentException>(() =>
            AudioLiveCodec.WriteEdit(
                new AudioLiveEdit.EventLabel(3, "mood", new string('x', AudioLiveEdit.MaximumEditBytes))
            )
        );
        Assert.Throws<ArgumentException>(() => AudioLiveCodec.ReadEditResult([]));
        Assert.ThrowsAny<JsonException>(() => AudioLiveCodec.ReadEditResult("bad"u8));
        Assert.Throws<ArgumentException>(() =>
            new AudioLiveEdit.EffectAdd(new AudioEffectTargetKind.Bus(AudioBusId.Master), AudioEffectKind.Custom)
        );
    }
}
