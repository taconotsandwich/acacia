using System.Text.Json;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioInspectionTests
{
    private static AudioInspection Fixture(string name) => AudioInspection.FromJson(
        File.ReadAllBytes(Path.Combine(AppContext.BaseDirectory, "Fixtures", $"audio-inspection-{name}.json")));

    [Fact]
    public void RustSnapshotPreservesTypedParametersHandlesAndIndependentStorage()
    {
        if (System.Environment.GetEnvironmentVariable("ACACIA_AUDIO_INSPECTION_REQUIRE_NO_REFLECTION") == "1")
            Assert.False(JsonSerializer.IsReflectionEnabledByDefault);
        var snapshot = Fixture("core");
        Assert.Equal(ulong.MaxValue, snapshot.SampleMemory.LimitBytes);
        var bank = Assert.Single(snapshot.Banks);
        Assert.Equal("owned", bank.Name);
        Assert.Equal(0u, bank.ResidencyLeases);
        Assert.False(bank.Unloading);
        Assert.Equal(2, bank.AssetCount);
        Assert.Equal(2, snapshot.BankAssets.Count);
        var clip = snapshot.BankAssets[0];
        Assert.Equal(bank.Id, clip.Bank);
        Assert.Equal("01234567-89ab-cdef-0123-456789abcdef", clip.Id.ToString());
        Assert.Equal("café", clip.Name);
        Assert.Equal(AudioBankAssetKind.Clip, clip.Kind);
        Assert.Equal($"bank:{bank.Id}/café", clip.Reference);
        Assert.Equal(AudioBankAssetKind.SourceGraph, snapshot.BankAssets[1].Kind);
        Assert.Equal("fedcba98-7654-3210-fedc-ba9876543210", snapshot.BankAssets[1].Id.ToString());
        var voice = Assert.Single(snapshot.Voices);
        Assert.Equal(new AudioVoiceId(1), voice.Id);
        Assert.Equal(AudioRenderState.Pending, voice.Status.State);
        Assert.Equal(0, voice.Status.PositionSeconds);
        Assert.False(voice.Status.Sustaining);
        Assert.Null(voice.GraphInputs);
        Assert.Null(voice.GraphId);
        var effect = Assert.Single(voice.Effects);
        Assert.Equal(AudioEffectKind.Custom, effect.Kind);
        Assert.Equal(AudioEffectTargetKind.Voice, effect.Handle.TargetKind);
        Assert.Equal(voice.Id, effect.Handle.Voice!.Id);
        Assert.True(effect.Handle.Generation > 0);
        Assert.Equal(AudioEffectLoadState.Ready, effect.LoadState);
        Assert.Null(effect.LoadError);
        Assert.Equal(4, effect.Parameters.Count);
        Assert.Equal(AudioEffectParameterValueKind.Float, effect.Parameters[0].Value.Kind);
        Assert.Equal(1f, effect.Parameters[0].Value.FloatValue);
        Assert.Equal(AudioEffectParameterValueKind.Integer, effect.Parameters[1].Value.Kind);
        Assert.Equal(1, effect.Parameters[1].Value.IntegerValue);
        Assert.Equal(AudioEffectParameterValueKind.Boolean, effect.Parameters[2].Value.Kind);
        Assert.True(effect.Parameters[2].Value.BooleanValue);
        AudioEffectParameterInfo info = effect.Parameters[3].Descriptor;
        Assert.Equal(AudioEffectParameterShapeKind.Data, info.Shape.Kind);
        Assert.Equal(16, info.Shape.MaxBytes);
        Assert.Equal(new byte[] { 1 }, info.Shape.DataDefault.ToArray());
        Assert.Equal(AudioEffectParameterValueKind.Data, effect.Parameters[3].Value.Kind);
        Assert.Equal(new byte[] { 3, 7 }, effect.Parameters[3].Value.DataValue.ToArray());
        var master = Assert.Single(snapshot.Buses, bus => bus.Id == 0);
        Assert.Equal(new[] { AudioEffectKind.Pan, AudioEffectKind.Gain, AudioEffectKind.MultibandDynamics }, master.Effects.Select(item => item.Kind));
        Assert.Equal(AudioBusId.Master, master.Effects[2].Sidechain);
        Assert.Null(master.Effects[0].Sidechain);
        Assert.Equal(AudioEffectTargetKind.Bus, master.Effects[0].Handle.TargetKind);
        Assert.Equal(64, master.Meter.Peak.Count);
        Assert.Null(master.Parent);
        var listener = Assert.Single(snapshot.Listeners);
        Assert.Equal(0, listener.Index);
        Assert.Equal(1, listener.Listener.Volume);
        Assert.True(listener.Listener.Enabled);
        var bytes = snapshot.ToJson();
        bytes[0] = 0;
        Assert.Equal(snapshot.ToJson(), AudioInspection.FromJson(snapshot.ToJson()).ToJson());
    }

    [Fact]
    public void RustEventSnapshotPreservesFullWidthClockAndParameterDefinitions()
    {
        var snapshot = Fixture("events");
        Assert.Equal(ulong.MaxValue - 1024, snapshot.DspSample);
        var events = Assert.IsType<AudioEventsInspection>(snapshot.Events);
        var instance = Assert.Single(events.Instances);
        Assert.Equal("music", instance.Name);
        Assert.Equal(EventState.Created, instance.State);
        var withVoices = System.Text.Json.Nodes.JsonNode.Parse(snapshot.ToJson())!;
        withVoices["events"]!["instances"]![0]!["voices"] = new System.Text.Json.Nodes.JsonArray(0);
        withVoices["events"]!["instances"]![0]!["retiring_voices"] = new System.Text.Json.Nodes.JsonArray(uint.MaxValue - 1);
        var playing = AudioInspection.FromJson(System.Text.Encoding.UTF8.GetBytes(withVoices.ToJsonString()));
        Assert.Equal(new AudioVoiceId(1), Assert.Single(playing.Events!.Instances[0].Voices));
        Assert.Equal(new AudioVoiceId(uint.MaxValue), Assert.Single(playing.Events.Instances[0].RetiringVoices));
        Assert.Equal(0.75f, instance.Parameters[1].Value);
        Assert.Equal(AudioEventParameterFlags.ReadOnly, instance.Parameters[1].Definition.Flags);
        var global = Assert.Single(events.Globals);
        var info = Assert.IsType<AudioEventParameterInfo.Labeled>(global.Definition);
        Assert.Equal(new[] { "quiet", "loud" }, info.Labels);
        Assert.Equal(AudioEventParameterFlags.Global, info.Flags);
        Assert.Equal(1, global.Value);
        Assert.NotEmpty(Assert.IsType<AudioBeatInspection>(snapshot.Beat).TempoMap);
        Assert.Equal(snapshot.DspSample, AudioInspection.FromJson(snapshot.ToJson()).DspSample);
    }

    [Fact]
    public void RustGraphSnapshotDiscoversTypedInputsAndNodePins()
    {
        var voice = Assert.Single(Fixture("graph").Voices);
        Assert.True(voice.GraphId > 0);
        var input = Assert.Single(voice.GraphInputs!);
        Assert.Equal("value", input.Name);
        Assert.Equal(AudioGraphSignal.Float, input.Signal);
        Assert.Equal(new AudioGraphPin(1, "out"), input.Source);
    }

    [Fact]
    public void InspectionRejectsUnavailableRuntimeMalformedAndOversizeSnapshots()
    {
        Assert.Throws<InvalidOperationException>(AudioInspection.Capture);
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioInspection.FromJson([]));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioInspection.FromJson(new byte[AudioInspection.MaxBytes + 1]));
        Assert.ThrowsAny<JsonException>(() => AudioInspection.FromJson("invalid"u8));
        Assert.Throws<KeyNotFoundException>(() => AudioInspection.FromJson("{}"u8));
    }

    [Fact]
    public void RustInputSnapshotDiscoversCaptureAndUninstantiatedProcessorMetadata()
    {
        var snapshot = Fixture("input");
        var input = Assert.IsType<AudioInputInspection>(snapshot.Input);
        Assert.Equal(AudioInputPermission.Granted, input.Permission);
        var session = Assert.Single(input.Sessions);
        Assert.True(session.Id > 0);
        Assert.True(session.Capturing);
        Assert.True(session.Suspended);
        Assert.Equal("Test Microphone", session.Format!.Value.DeviceName);
        Assert.Equal(48000u, session.Format.Value.CaptureSampleRate);
        Assert.Equal(3ul, session.AvailableFrames);
        Assert.Equal(3ul, session.Position.Captured);
        Assert.Equal(0ul, session.Position.Consumed);
        Assert.Equal(ulong.MaxValue - 1024, session.Position.DspSample);
        Assert.Equal(AudioInputProcessingState.Unknown, session.Processing!.Value.EchoCancellation);
        Assert.Null(session.MonitorVoice);
        var withMonitor = System.Text.Json.Nodes.JsonNode.Parse(snapshot.ToJson())!;
        withMonitor["input"]!["sessions"]![0]!["monitor_voice"] = 0;
        var monitored = AudioInspection.FromJson(System.Text.Encoding.UTF8.GetBytes(withMonitor.ToJsonString()));
        Assert.Equal(new AudioVoiceId(1), Assert.Single(monitored.Input!.Sessions).MonitorVoice);
        Assert.Null(session.MonitorDrift);
        Assert.Null(session.Error);
        var registry = Assert.IsType<AudioProcessorsInspection>(snapshot.Processors);
        var processor = Assert.Single(registry.Factories);
        Assert.Equal("test processor", processor.Name);
        Assert.Equal(AudioProcessorKind.Dsp, processor.Kind);
        Assert.Equal(0ul, processor.LiveInstances);
        Assert.Equal(0ul, processor.FaultCount);
        Assert.Equal(4, processor.Parameters.Count);
        AudioEffectParameterInfo data = processor.Parameters[3];
        Assert.Equal("curve", data.Name);
        Assert.Equal(AudioEffectParameterShapeKind.Data, data.Shape.Kind);
        Assert.Equal(8, data.Shape.MaxBytes);
        Assert.Equal(new byte[] { 1 }, data.Shape.DataDefault.ToArray());
        Assert.Empty(registry.Plugins);
        Assert.Null(Fixture("core").Input);
        Assert.Null(Fixture("core").Processors);
    }

    [Fact]
    public void RustPluginSnapshotRetainsNamesAndFactoryLinksAfterUnload()
    {
        var registry = Assert.IsType<AudioProcessorsInspection>(Fixture("plugins").Processors);
        var plugin = Assert.Single(registry.Plugins);
        Assert.Equal("fixture", plugin.Name);
        Assert.Equal("processor", Path.GetFileNameWithoutExtension(plugin.Path));
        Assert.Equal(2, registry.Factories.Count);
        Assert.Equal(plugin.Processors.Order(), registry.Factories.Select(factory => factory.Id).Order());
        Assert.Contains(registry.Factories, factory => factory.Kind == AudioProcessorKind.Dsp && factory.Name == "gain");
        Assert.Contains(registry.Factories, factory => factory.Kind == AudioProcessorKind.Spatializer && factory.Name == "position");
    }

    [Fact]
    public void AudioEffectParameterValueGuardsWrongVariantAccessAndComparesByValue()
    {
        var floating = AudioEffectParameterValue.Float(1.5f);
        Assert.Equal(AudioEffectParameterValueKind.Float, floating.Kind);
        Assert.Equal(1.5f, floating.FloatValue);
        Assert.Throws<InvalidOperationException>(() => _ = floating.IntegerValue);
        Assert.Throws<InvalidOperationException>(() => _ = floating.BooleanValue);
        Assert.Throws<InvalidOperationException>(() => _ = floating.DataValue);

        var integer = AudioEffectParameterValue.Integer(7);
        Assert.Equal(AudioEffectParameterValueKind.Integer, integer.Kind);
        Assert.Equal(7, integer.IntegerValue);
        Assert.Throws<InvalidOperationException>(() => _ = integer.FloatValue);
        Assert.Throws<InvalidOperationException>(() => _ = integer.BooleanValue);
        Assert.Throws<InvalidOperationException>(() => _ = integer.DataValue);

        var boolean = AudioEffectParameterValue.Boolean(true);
        Assert.Equal(AudioEffectParameterValueKind.Boolean, boolean.Kind);
        Assert.True(boolean.BooleanValue);
        Assert.Throws<InvalidOperationException>(() => _ = boolean.FloatValue);
        Assert.Throws<InvalidOperationException>(() => _ = boolean.IntegerValue);
        Assert.Throws<InvalidOperationException>(() => _ = boolean.DataValue);

        var data = AudioEffectParameterValue.Data(new byte[] { 3, 7 });
        Assert.Equal(AudioEffectParameterValueKind.Data, data.Kind);
        Assert.Equal(new byte[] { 3, 7 }, data.DataValue.ToArray());
        Assert.Equal(data, AudioEffectParameterValue.Data(new byte[] { 3, 7 }));
        Assert.NotEqual(data, AudioEffectParameterValue.Data(new byte[] { 3, 8 }));
        Assert.Throws<InvalidOperationException>(() => _ = data.FloatValue);
        Assert.Throws<InvalidOperationException>(() => _ = data.IntegerValue);
        Assert.Throws<InvalidOperationException>(() => _ = data.BooleanValue);
    }

    [Fact]
    public void AudioEffectParameterShapeGuardsWrongVariantAccessAndComparesByValue()
    {
        var floating = AudioEffectParameterShape.Float(0f, 4f, 1f);
        Assert.Equal(AudioEffectParameterShapeKind.Float, floating.Kind);
        Assert.Equal((0f, 4f, 1f), (floating.FloatMin, floating.FloatMax, floating.FloatDefault));
        Assert.Throws<InvalidOperationException>(() => _ = floating.IntegerMin);
        Assert.Throws<InvalidOperationException>(() => _ = floating.IntegerMax);
        Assert.Throws<InvalidOperationException>(() => _ = floating.IntegerDefault);
        Assert.Throws<InvalidOperationException>(() => _ = floating.BooleanDefault);
        Assert.Throws<InvalidOperationException>(() => _ = floating.MaxBytes);
        Assert.Throws<InvalidOperationException>(() => _ = floating.DataDefault);

        var integer = AudioEffectParameterShape.Integer(-4, 4, 1);
        Assert.Equal(AudioEffectParameterShapeKind.Integer, integer.Kind);
        Assert.Equal((-4, 4, 1), (integer.IntegerMin, integer.IntegerMax, integer.IntegerDefault));
        Assert.Throws<InvalidOperationException>(() => _ = integer.FloatMin);
        Assert.Throws<InvalidOperationException>(() => _ = integer.FloatMax);
        Assert.Throws<InvalidOperationException>(() => _ = integer.FloatDefault);
        Assert.Throws<InvalidOperationException>(() => _ = integer.BooleanDefault);
        Assert.Throws<InvalidOperationException>(() => _ = integer.MaxBytes);
        Assert.Throws<InvalidOperationException>(() => _ = integer.DataDefault);

        var boolean = AudioEffectParameterShape.Boolean(true);
        Assert.Equal(AudioEffectParameterShapeKind.Boolean, boolean.Kind);
        Assert.True(boolean.BooleanDefault);
        Assert.Throws<InvalidOperationException>(() => _ = boolean.FloatMin);
        Assert.Throws<InvalidOperationException>(() => _ = boolean.FloatMax);
        Assert.Throws<InvalidOperationException>(() => _ = boolean.FloatDefault);
        Assert.Throws<InvalidOperationException>(() => _ = boolean.IntegerMin);
        Assert.Throws<InvalidOperationException>(() => _ = boolean.IntegerMax);
        Assert.Throws<InvalidOperationException>(() => _ = boolean.IntegerDefault);
        Assert.Throws<InvalidOperationException>(() => _ = boolean.MaxBytes);
        Assert.Throws<InvalidOperationException>(() => _ = boolean.DataDefault);

        var data = AudioEffectParameterShape.Data(16, new byte[] { 1, 2 });
        Assert.Equal(AudioEffectParameterShapeKind.Data, data.Kind);
        Assert.Equal(16, data.MaxBytes);
        Assert.Equal(new byte[] { 1, 2 }, data.DataDefault.ToArray());
        Assert.Equal(data, AudioEffectParameterShape.Data(16, new byte[] { 1, 2 }));
        Assert.NotEqual(data, AudioEffectParameterShape.Data(16, new byte[] { 1, 3 }));
        Assert.Equal(
            new AudioEffectParameterInfo("curve", data),
            new AudioEffectParameterInfo("curve", AudioEffectParameterShape.Data(16, new byte[] { 1, 2 })));
        Assert.Throws<InvalidOperationException>(() => _ = data.FloatMin);
        Assert.Throws<InvalidOperationException>(() => _ = data.FloatMax);
        Assert.Throws<InvalidOperationException>(() => _ = data.FloatDefault);
        Assert.Throws<InvalidOperationException>(() => _ = data.IntegerMin);
        Assert.Throws<InvalidOperationException>(() => _ = data.IntegerMax);
        Assert.Throws<InvalidOperationException>(() => _ = data.IntegerDefault);
        Assert.Throws<InvalidOperationException>(() => _ = data.BooleanDefault);
    }
}
