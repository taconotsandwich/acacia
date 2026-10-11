using System.Text.Json;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioLiveUpdateTests
{
    private const string Token = "12345678901234567890123456789012";
    private static JsonDocument Fixture() => JsonDocument.Parse(File.ReadAllBytes(
        Path.Combine(AppContext.BaseDirectory, "Fixtures", "audio-live-update.json")));

    [Fact]
    public void ManagedRequestsMatchEveryRustEditIncludingTypedValuesAndFullWidthClocks()
    {
        if (Environment.GetEnvironmentVariable("ACACIA_AUDIO_LIVE_REQUIRE_NO_REFLECTION") == "1")
            Assert.False(JsonSerializer.IsReflectionEnabledByDefault);
        var effect = new AudioEffect(new FfiAudioEffectHandle { TargetKind = 1, TargetId = 7, Slot = 1, Generation = ulong.MaxValue });
        string display = new AudioLiveRequest(1, Token, new AudioLiveCommand.Edit(2, new AudioLiveEdit.EffectRemove(effect))).ToString();
        Assert.DoesNotContain(Token, display);
        Assert.Contains(ulong.MaxValue.ToString(), display);
        var fade = AudioFade.SCurve(0.5f);
        using var config = JsonDocument.Parse("{\"type\":\"Gain\",\"gain_db\":-6}");
        AudioLiveEdit[] edits = [
            new AudioLiveEdit.MasterVolume(0.5f), new AudioLiveEdit.ClockPause(true),
            new AudioLiveEdit.VoiceVolume(new AudioVoiceId(8), 0.5f, fade), new AudioLiveEdit.VoiceRate(new AudioVoiceId(8), 2), new AudioLiveEdit.VoicePan(new AudioVoiceId(8), -0.5f),
            new AudioLiveEdit.VoicePause(new AudioVoiceId(8), true), new AudioLiveEdit.VoiceStop(new AudioVoiceId(8), fade), new AudioLiveEdit.VoiceSeek(new AudioVoiceId(8), 0.5f),
            new AudioLiveEdit.VoiceLoop(new AudioVoiceId(8), true), new AudioLiveEdit.VoiceKeyOff(new AudioVoiceId(8)),
            new AudioLiveEdit.BusVolume(0, 0.5f, fade), new AudioLiveEdit.BusMute(0, true), new AudioLiveEdit.BusSolo(0, true),
            new AudioLiveEdit.BusPause(0, true), new AudioLiveEdit.BusSend(0, 1, 0.5f, true), new AudioLiveEdit.VcaVolume(2, 0.5f, fade),
            new AudioLiveEdit.EffectParameter(effect, 0, new AudioEffectValue.Float(0.5f)),
            new AudioLiveEdit.EffectParameter(effect, 1, new AudioEffectValue.Integer(3)),
            new AudioLiveEdit.EffectParameter(effect, 2, new AudioEffectValue.Boolean(true)),
            new AudioLiveEdit.EffectParameter(effect, 3, new AudioEffectValue.Data(new byte[] { 8, 9 })),
            new AudioLiveEdit.EffectBypass(effect, true), new AudioLiveEdit.EffectMove(effect, 2), new AudioLiveEdit.EffectRemove(effect),
            new AudioLiveEdit.EffectAdd(new(AudioBusId.Master), config.RootElement),
            new AudioLiveEdit.EventStart(5, new(Quantization.NextBeatMultiple, 3)), new AudioLiveEdit.EventStop(5, fade),
            new AudioLiveEdit.EventVolume(5, 0.5f), new AudioLiveEdit.EventRate(5, 2), new AudioLiveEdit.EventPause(5, true),
            new AudioLiveEdit.EventSeek(5, 0.5), new AudioLiveEdit.EventKeyOff(5), new AudioLiveEdit.EventParameter(5, "mood", 0.5f),
            new AudioLiveEdit.EventLabel(5, "mood", "café"), new AudioLiveEdit.GlobalParameter("mood", 0.5f), new AudioLiveEdit.Tempo(120),
            new AudioLiveEdit.GraphValue(new AudioVoiceId(8), ulong.MaxValue - 2, "value", new AudioGraphValue(0.5f), ulong.MaxValue),
            new AudioLiveEdit.GraphValue(new AudioVoiceId(8), ulong.MaxValue - 2, "value", new AudioGraphValue(3), ulong.MaxValue),
            new AudioLiveEdit.GraphValue(new AudioVoiceId(8), ulong.MaxValue - 2, "value", new AudioGraphValue(true), ulong.MaxValue),
            new AudioLiveEdit.GraphTrigger(new AudioVoiceId(8), ulong.MaxValue - 2, "trigger", ulong.MaxValue),
            new AudioLiveEdit.GraphDefinition(new AudioVoiceId(8), ulong.MaxValue - 2,
                new AudioSourceGraphDefinition().Node(1, AudioSourceGraphNode.Clip("bank:1/café", 1, looping: true))
                    .Output("audio", new AudioGraphPin(1, "audio")), ulong.MaxValue, fade),
        ];
        using var fixture = Fixture();
        var requests = fixture.RootElement.GetProperty("requests");
        Assert.Equal(edits.Length, requests.GetArrayLength());
        for (int index = 0; index < edits.Length; index++) {
            using var actual = JsonDocument.Parse(new AudioLiveRequest(ulong.MaxValue, Token,
                new AudioLiveCommand.Edit(ulong.MaxValue - 1, edits[index])).ToJson());
            Assert.True(JsonElement.DeepEquals(requests[index], actual.RootElement), $"Wire mismatch for {edits[index].GetType().Name} at {index}");
        }
    }

    [Fact]
    public void DefinitionEditsOwnTheirPayloadAndEncodeWithoutNativeValidationOrReflection()
    {
        var graph = new AudioSourceGraphDefinition()
            .Node(1, AudioSourceGraphNode.Oscillator(new() { NoiseSeed = uint.MaxValue }))
            .Output("audio", new AudioGraphPin(1, "audio"));
        var edit = new AudioLiveEdit.GraphDefinition(new AudioVoiceId(8), ulong.MaxValue, graph);
        graph.Node(2, AudioSourceGraphNode.Gain(1));
        using var message = JsonDocument.Parse(new AudioLiveRequest(1, Token,
            new AudioLiveCommand.Edit(2, edit)).ToJson());
        var definition = message.RootElement.GetProperty("command").GetProperty("edit").GetProperty("definition");
        Assert.Single(definition.GetProperty("nodes").EnumerateArray());
        Assert.Equal(uint.MaxValue, definition.GetProperty("nodes")[0].GetProperty("kind").GetProperty("options").GetProperty("noise_seed").GetUInt32());
        Assert.Throws<ArgumentOutOfRangeException>(() => new AudioLiveEdit.GraphDefinition(new AudioVoiceId(8), 1, graph,
            options: new() { ControlCapacity = 0 }));
    }

    [Fact]
    public void RustResponsesDecodeSnapshotsCreatedEffectsAndEveryError()
    {
        using var fixture = Fixture();
        var responses = fixture.RootElement.GetProperty("responses").EnumerateArray()
            .Select(value => AudioLiveResponse.FromJson(System.Text.Encoding.UTF8.GetBytes(value.GetRawText()))).ToArray();
        Assert.All(responses, response => { Assert.Equal(ulong.MaxValue, response.Id); Assert.Equal(ulong.MaxValue - 1, response.Runtime); });
        var snapshot = Assert.IsType<AudioLiveOutcome.Snapshot>(responses[0].Outcome).Inspection;
        Assert.Equal("Master", snapshot.Buses[0].Path);
        Assert.Null(Assert.IsType<AudioLiveOutcome.Applied>(responses[1].Outcome).AddedEffect);
        var created = Assert.IsType<AudioLiveOutcome.Applied>(responses[2].Outcome).AddedEffect!.Value;
        Assert.Equal(ulong.MaxValue, created.Generation);
        Assert.Equal(1, created.Slot);
        Assert.Equal(AudioEffectTargetKind.Voice, created.TargetKind);
        Assert.Equal(new[] { AudioLiveErrorCode.Unauthorized, AudioLiveErrorCode.StaleRuntime, AudioLiveErrorCode.InvalidRequest, AudioLiveErrorCode.QueueFull },
            responses.Skip(3).Select(response => Assert.IsType<AudioLiveOutcome.Error>(response.Outcome).Code));
    }

    [Fact]
    public void InspectionRequestsAndEffectDefaultsUseRuntimeShapes()
    {
        using var inspect = JsonDocument.Parse(new AudioLiveRequest(7, Token, new AudioLiveCommand.Inspect()).ToJson());
        Assert.Equal("inspect", inspect.RootElement.GetProperty("command").GetProperty("kind").GetString());
        var voiceTarget = new AudioLiveTarget(new AudioVoiceId(8));
        Assert.Equal(new AudioVoiceId(8), voiceTarget.Voice);
        Assert.Null(voiceTarget.Bus);
        using var voiceEdit = JsonDocument.Parse(new AudioLiveRequest(1, Token,
            new AudioLiveCommand.Edit(2, new AudioLiveEdit.EffectAdd(voiceTarget, AudioEffectType.Gain))).ToJson());
        Assert.Equal(7u, voiceEdit.RootElement.GetProperty("command").GetProperty("edit").GetProperty("target").GetProperty("Voice").GetUInt32());
        var edit = new AudioLiveEdit.EffectAdd(new(AudioBusId.Master), AudioEffectType.Gain);
        Assert.Equal("Gain", edit.Config.GetProperty("type").GetString());
        var convolution = new AudioLiveEdit.EffectAdd(new(AudioBusId.Master), AudioEffectType.ConvolutionReverb);
        Assert.Equal("", convolution.Config.GetProperty("ir").GetString());
        using var start = JsonDocument.Parse(new AudioLiveRequest(7, Token, new AudioLiveCommand.Edit(8, new AudioLiveEdit.EventStart(1))).ToJson());
        Assert.Equal("immediate", start.RootElement.GetProperty("command").GetProperty("edit").GetProperty("quantization").GetProperty("type").GetString());
    }

    [Fact]
    public void InvalidRequestsAndUnavailableNativeWorldFailBeforeOpeningSockets()
    {
        Assert.Throws<InvalidOperationException>(() => new AudioLiveRequest(1, Token,
            new AudioLiveCommand.Edit(2, new AudioLiveEdit.VoicePause(AudioVoiceId.Empty, true))).ToJson());
        Assert.Throws<InvalidOperationException>(() => new AudioLiveTarget(AudioVoiceId.Empty));
        Assert.Throws<ArgumentException>(() => new AudioLiveSession("short"));
        Assert.Throws<ArgumentException>(() => new AudioLiveRequest(0, "short", new AudioLiveCommand.Inspect()).ToJson());
        Assert.Throws<InvalidOperationException>(() => new AudioLiveSession(Token));
        Assert.Throws<InvalidOperationException>(() => AudioLiveUpdate.Bind(new() { Token = Token }));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioLiveUpdate.Bind(new() { MaxClients = 0 }));
        Assert.Throws<ArgumentException>(() => AudioLiveUpdate.Bind(new() { Address = "not an endpoint" }));
        Assert.Throws<ArgumentException>(() => new AudioLiveRequest(1, Token,
            new AudioLiveCommand.Edit(2, new AudioLiveEdit.EventLabel(3, "mood", new string('x', AudioLiveRequest.MaximumBytes)))).ToJson());
        Assert.Throws<ArgumentException>(() => AudioLiveResponse.FromJson([]));
        Assert.ThrowsAny<JsonException>(() => AudioLiveResponse.FromJson("bad"u8));
        Assert.Throws<ArgumentException>(() => new AudioLiveEdit.EffectAdd(new(AudioBusId.Master), AudioEffectType.Custom));
    }
}
