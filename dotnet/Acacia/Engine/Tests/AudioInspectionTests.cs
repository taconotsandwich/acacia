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
        if (Environment.GetEnvironmentVariable("ACACIA_AUDIO_INSPECTION_REQUIRE_NO_REFLECTION") == "1")
            Assert.False(JsonSerializer.IsReflectionEnabledByDefault);
        var snapshot = Fixture("core");
        Assert.Equal(ulong.MaxValue, snapshot.SampleMemory.LimitBytes);
        Assert.Equal("owned", Assert.Single(snapshot.Banks).Name);
        var voice = Assert.Single(snapshot.Voices);
        Assert.Equal(AudioRenderState.Pending, voice.Status.State);
        Assert.Equal(0, voice.Status.PositionSeconds);
        Assert.False(voice.Status.Sustaining);
        Assert.Null(voice.GraphInputs);
        var effect = Assert.Single(voice.Effects);
        Assert.Equal(AudioEffectType.Custom, effect.Kind);
        Assert.Equal(AudioEffectTargetKind.Voice, effect.Handle.TargetKind);
        Assert.True(effect.Handle.Generation > 0);
        Assert.Equal(AudioEffectLoadState.Ready, effect.LoadState);
        Assert.Null(effect.LoadError);
        Assert.Equal(4, effect.Parameters.Count);
        Assert.Equal(1f, Assert.IsType<AudioEffectValue.Float>(effect.Parameters[0].Value).Value);
        Assert.Equal(1, Assert.IsType<AudioEffectValue.Integer>(effect.Parameters[1].Value).Value);
        Assert.True(Assert.IsType<AudioEffectValue.Boolean>(effect.Parameters[2].Value).Value);
        var info = Assert.IsType<AudioEffectParameterInfo.Data>(effect.Parameters[3].Descriptor);
        Assert.Equal(16, info.MaxBytes);
        Assert.Equal(new byte[] { 1 }, info.Default.ToArray());
        Assert.Equal(new byte[] { 3, 7 }, Assert.IsType<AudioEffectValue.Data>(effect.Parameters[3].Value).Value.ToArray());
        var master = Assert.Single(snapshot.Buses, bus => bus.Id == 0);
        Assert.Equal(new[] { AudioEffectType.Pan, AudioEffectType.Gain }, master.Effects.Select(item => item.Kind));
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
        Assert.Equal(4, instance.Builtins.Count);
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
        var input = Assert.Single(Assert.Single(Fixture("graph").Voices).GraphInputs!);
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
}
