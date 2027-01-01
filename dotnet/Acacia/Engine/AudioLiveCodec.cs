using System.Text.Json;
using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal static class AudioLiveCodec
{
    internal static byte[] WriteEdit(AudioLiveEdit edit)
    {
        ArgumentNullException.ThrowIfNull(edit);
        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream))
        {
            writer.WriteStartObject();
            WriteEdit(writer, edit);
            writer.WriteEndObject();
        }
        if (stream.Length > AudioLiveEdit.MaximumEditBytes)
            throw new ArgumentException("Audio live edit exceeds its byte limit.", nameof(edit));
        return stream.ToArray();
    }

    private static void WriteEdit(Utf8JsonWriter w, AudioLiveEdit edit)
    {
        ArgumentNullException.ThrowIfNull(edit);
        w.WriteString("operation", JsonNamingPolicy.SnakeCaseLower.ConvertName(edit.GetType().Name));
        switch (edit)
        {
            case AudioLiveEdit.GraphDefinition v:
                w.WriteNumber("voice", v.Voice.NativeValue);
                w.WriteNumber("graph_id", v.GraphId);
                w.WritePropertyName("definition");
                v.Definition.WriteTo(w);
                w.WriteStartObject("options");
                w.WriteNumber("tail_seconds", v.Options.TailSeconds);
                w.WriteNumber("control_capacity", v.Options.ControlCapacity);
                w.WriteEndObject();
                w.WriteNumber("at", v.At);
                Fade(w, v.Fade);
                break;
            case AudioLiveEdit.MasterVolume v:
                w.WriteNumber("volume", v.Volume);
                break;
            case AudioLiveEdit.ClockPause v:
                w.WriteBoolean("paused", v.Paused);
                break;
            case AudioLiveEdit.VoiceVolume v:
                w.WriteNumber("voice", v.Voice.NativeValue);
                w.WriteNumber("volume", v.Volume);
                Fade(w, v.Fade);
                break;
            case AudioLiveEdit.VoiceRate v:
                w.WriteNumber("voice", v.Voice.NativeValue);
                w.WriteNumber("playback_rate", v.PlaybackRate);
                break;
            case AudioLiveEdit.VoicePan v:
                w.WriteNumber("voice", v.Voice.NativeValue);
                w.WriteNumber("pan", v.Pan);
                break;
            case AudioLiveEdit.VoicePause v:
                w.WriteNumber("voice", v.Voice.NativeValue);
                w.WriteBoolean("paused", v.Paused);
                break;
            case AudioLiveEdit.VoiceStop v:
                w.WriteNumber("voice", v.Voice.NativeValue);
                Fade(w, v.Fade);
                break;
            case AudioLiveEdit.VoiceSeek v:
                w.WriteNumber("voice", v.Voice.NativeValue);
                w.WriteNumber("seconds", v.Seconds);
                break;
            case AudioLiveEdit.VoiceLoop v:
                w.WriteNumber("voice", v.Voice.NativeValue);
                w.WriteBoolean("looping", v.Looping);
                break;
            case AudioLiveEdit.VoiceKeyOff v:
                w.WriteNumber("voice", v.Voice.NativeValue);
                break;
            case AudioLiveEdit.BusVolume v:
                w.WriteNumber("bus", v.Bus);
                w.WriteNumber("volume", v.Volume);
                Fade(w, v.Fade);
                break;
            case AudioLiveEdit.BusMute v:
                w.WriteNumber("bus", v.Bus);
                w.WriteBoolean("muted", v.Muted);
                break;
            case AudioLiveEdit.BusSolo v:
                w.WriteNumber("bus", v.Bus);
                w.WriteBoolean("soloed", v.Soloed);
                break;
            case AudioLiveEdit.BusPause v:
                w.WriteNumber("bus", v.Bus);
                w.WriteBoolean("paused", v.Paused);
                break;
            case AudioLiveEdit.BusSend v:
                w.WriteNumber("source", v.Source);
                w.WriteNumber("target", v.Target);
                w.WriteNumber("level", v.Level);
                w.WriteString("tap", v.Tap.ToString());
                break;
            case AudioLiveEdit.VcaVolume v:
                w.WriteNumber("vca", v.Vca.Value);
                w.WriteNumber("volume", v.Volume);
                Fade(w, v.Fade);
                break;
            case AudioLiveEdit.EffectParameter v:
                Effect(w, v.Effect);
                w.WriteNumber("index", v.Index);
                Value(w, v.Value);
                break;
            case AudioLiveEdit.EffectBypass v:
                Effect(w, v.Effect);
                w.WriteBoolean("bypass", v.Bypass);
                break;
            case AudioLiveEdit.EffectMove v:
                Effect(w, v.Effect);
                w.WriteNumber("position", v.Position);
                break;
            case AudioLiveEdit.EffectRemove v:
                Effect(w, v.Effect);
                break;
            case AudioLiveEdit.EffectAdd v:
                Target(w, v.Target);
                w.WritePropertyName("config");
                v.Config.WriteTo(w);
                break;
            case AudioLiveEdit.EventStart v:
                w.WriteNumber("event", v.Event);
                Quantize(w, v.Quantization);
                break;
            case AudioLiveEdit.EventStop v:
                w.WriteNumber("event", v.Event);
                Fade(w, v.Fade);
                break;
            case AudioLiveEdit.EventVolume v:
                w.WriteNumber("event", v.Event);
                w.WriteNumber("volume", v.Volume);
                break;
            case AudioLiveEdit.EventRate v:
                w.WriteNumber("event", v.Event);
                w.WriteNumber("playback_rate", v.PlaybackRate);
                break;
            case AudioLiveEdit.EventPause v:
                w.WriteNumber("event", v.Event);
                w.WriteBoolean("paused", v.Paused);
                break;
            case AudioLiveEdit.EventSeek v:
                w.WriteNumber("event", v.Event);
                w.WriteNumber("seconds", v.Seconds);
                break;
            case AudioLiveEdit.EventKeyOff v:
                w.WriteNumber("event", v.Event);
                break;
            case AudioLiveEdit.EventParameter v:
                w.WriteNumber("event", v.Event);
                w.WriteString("name", v.Name);
                w.WriteNumber("value", v.Value);
                break;
            case AudioLiveEdit.EventLabel v:
                w.WriteNumber("event", v.Event);
                w.WriteString("name", v.Name);
                w.WriteString("label", v.Label);
                break;
            case AudioLiveEdit.GlobalParameter v:
                w.WriteString("name", v.Name);
                w.WriteNumber("value", v.Value);
                break;
            case AudioLiveEdit.Tempo v:
                w.WriteNumber("bpm", v.Bpm);
                break;
            case AudioLiveEdit.GraphTrigger v:
                w.WriteNumber("voice", v.Voice.NativeValue);
                w.WriteNumber("graph_id", v.GraphId);
                w.WriteString("name", v.Name);
                w.WriteNumber("at", v.At);
                break;
            case AudioLiveEdit.GraphValue v:
                w.WriteNumber("voice", v.Voice.NativeValue);
                w.WriteNumber("graph_id", v.GraphId);
                w.WriteString("name", v.Name);
                w.WriteNumber("at", v.At);
                w.WriteStartObject("value");
                switch (v.Value)
                {
                    case AudioGraphValue.Float number:
                        w.WriteString("type", "float");
                        w.WriteNumber("value", number.Value);
                        break;
                    case AudioGraphValue.Integer number:
                        w.WriteString("type", "integer");
                        w.WriteNumber("value", number.Value);
                        break;
                    case AudioGraphValue.Boolean flag:
                        w.WriteString("type", "boolean");
                        w.WriteBoolean("value", flag.Value);
                        break;
                    default:
                        throw new ArgumentException("Live graph value has no value.", nameof(edit));
                }
                w.WriteEndObject();
                break;
            default:
                throw new ArgumentException("Unknown live-update edit.", nameof(edit));
        }
    }

    private static void Fade(Utf8JsonWriter w, AudioFade fade)
    {
        _ = AudioGuards.FadeMilliseconds(fade, nameof(fade));
        w.WriteStartObject("fade");
        w.WriteNumber("seconds", fade.Seconds);
        w.WriteString("shape", JsonNamingPolicy.SnakeCaseLower.ConvertName(fade.Shape.ToString()));
        w.WriteEndObject();
    }

    private static void Quantize(Utf8JsonWriter w, Quantization grid)
    {
        AudioClock.Validate(grid);
        w.WriteStartObject("quantization");
        w.WriteString("type", grid.SerdeTypeName);
        if (grid.HasMultiple)
            w.WriteNumber("multiple", grid.WireMultiple);
        w.WriteEndObject();
    }

    private static void Target(Utf8JsonWriter w, AudioEffectTargetKind target)
    {
        ArgumentNullException.ThrowIfNull(target);
        w.WriteStartObject("target");
        WriteTarget(w, target);
        w.WriteEndObject();
    }

    private static void WriteTarget(Utf8JsonWriter w, AudioEffectTargetKind target)
    {
        if (target is AudioEffectTargetKind.Bus bus)
            w.WriteNumber("Bus", bus.Id.Value);
        else
            w.WriteNumber("Voice", ((AudioEffectTargetKind.Voice)target).Id.NativeValue);
    }

    private static void Effect(Utf8JsonWriter w, AudioEffect effect)
    {
        var handle = effect.RequireHandle();
        w.WriteStartObject("effect");
        w.WriteStartObject("target");
        WriteTarget(w, effect.TargetKind);
        w.WriteEndObject();
        w.WriteNumber("slot", handle.Slot);
        w.WriteNumber("generation", handle.Generation);
        w.WriteEndObject();
    }

    private static void Value(Utf8JsonWriter w, AudioEffectParameterValue value)
    {
        w.WriteStartObject("value");
        switch (value)
        {
            case AudioEffectParameterValue.Float v:
                w.WriteNumber("Float", v.Value);
                break;
            case AudioEffectParameterValue.Integer v:
                w.WriteNumber("Integer", v.Value);
                break;
            case AudioEffectParameterValue.Boolean v:
                w.WriteBoolean("Boolean", v.Value);
                break;
            case AudioEffectParameterValue.Data v:
                w.WriteStartArray("Data");
                foreach (byte b in v.Value.Span)
                    w.WriteNumberValue(b);
                w.WriteEndArray();
                break;
            default:
                throw new ArgumentException("Unknown effect value.", nameof(value));
        }
        w.WriteEndObject();
    }

    internal static AudioEffect? ReadEditResult(ReadOnlySpan<byte> bytes)
    {
        if (bytes.IsEmpty || bytes.Length > 16 * 1024 * 1024)
            throw new ArgumentException("Invalid live-edit result size.", nameof(bytes));
        using var document = JsonDocument.Parse(bytes.ToArray());
        var result = document.RootElement;
        if (result.GetProperty("kind").GetString() == "accepted")
            return null;
        if (result.GetProperty("kind").GetString() != "effect")
            throw new JsonException("Unknown live-edit result.");
        var handle = result.GetProperty("handle");
        var target = handle.GetProperty("target");
        bool bus = target.TryGetProperty("Bus", out var id);
        if (!bus)
            id = target.GetProperty("Voice");
        return new AudioEffect(
            new FfiAudioEffectHandle
            {
                TargetKind = bus ? (byte)0 : (byte)1,
                TargetId = id.GetUInt32(),
                Slot = handle.GetProperty("slot").GetUInt32(),
                Generation = handle.GetProperty("generation").GetUInt64(),
            }
        );
    }
}
