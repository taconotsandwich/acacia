using System.Numerics;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.Json.Serialization.Metadata;
using Acacia.Engine.Audio;
using Acacia.Engine.Input;

namespace Acacia.Engine;

internal static class AudioInspectionReader
{
    private static readonly JsonSerializerOptions Options = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower,
        RespectRequiredConstructorParameters = true,
        RespectNullableAnnotations = true,
        Converters =
        {
            new AudioInspectionVoiceIdConverter(),
            new AudioInspectionVcaIdConverter(),
            new JsonStringEnumConverter<AudioRenderState>(JsonNamingPolicy.SnakeCaseLower, false),
            new JsonStringEnumConverter<AudioListenerBlend>(JsonNamingPolicy.SnakeCaseLower, false),
            new JsonStringEnumConverter<AudioEffectKind>(JsonNamingPolicy.SnakeCaseLower, false),
            new JsonStringEnumConverter<EventState>(JsonNamingPolicy.SnakeCaseLower, false),
            new JsonStringEnumConverter<AudioInputPermission>(JsonNamingPolicy.SnakeCaseLower, false),
            new JsonStringEnumConverter<AudioInputProcessingState>(JsonNamingPolicy.SnakeCaseLower, false),
            new JsonStringEnumConverter<AudioProcessorKind>(JsonNamingPolicy.SnakeCaseLower, false),
        },
    };
    private static readonly AudioInspectionJsonContext Context = new(Options);

    internal static T Read<T>(JsonElement value) =>
        value.Deserialize(
            (JsonTypeInfo<T>)(
                Context.GetTypeInfo(typeof(T)) ?? throw new JsonException("Unregistered audio inspection type.")
            )
        ) ?? throw new JsonException("Missing audio inspection value.");

    internal static IReadOnlyList<T> List<T>(JsonElement root, string key, Func<JsonElement, T> read) =>
        Array.AsReadOnly(root.GetProperty(key).EnumerateArray().Select(read).ToArray());

    private static string Text(JsonElement root, string key) =>
        root.GetProperty(key).GetString() ?? throw new JsonException("Missing audio inspection text.");

    private static string? OptionalText(JsonElement root, string key) => root.GetProperty(key).GetString();

    private static uint? OptionalId(JsonElement root, string key) =>
        root.GetProperty(key).ValueKind == JsonValueKind.Null ? null : root.GetProperty(key).GetUInt32();

    private static float Float(JsonElement root, string key) => root.GetProperty(key).GetSingle();

    private static bool Bool(JsonElement root, string key) => root.GetProperty(key).GetBoolean();

    private static Vector3 Vector(JsonElement value) =>
        new(value[0].GetSingle(), value[1].GetSingle(), value[2].GetSingle());

    internal static AudioListenerInspection Listener(JsonElement value)
    {
        var listener = value.GetProperty("listener");
        return new(
            value.GetProperty("index").GetInt32(),
            new AudioListener
            {
                Position = Vector(listener.GetProperty("position")),
                Velocity = Vector(listener.GetProperty("velocity")),
                Forward = Vector(listener.GetProperty("forward")),
                Up = Vector(listener.GetProperty("up")),
                Volume = Float(listener, "volume"),
                Weight = Float(listener, "weight"),
                Enabled = Bool(listener, "enabled"),
            }
        );
    }

    internal static AudioBankAssetInspection BankAsset(JsonElement value) =>
        new(
            value.GetProperty("bank").GetUInt64(),
            AssetId.FromUuid(value.GetProperty("id").GetGuid()),
            Text(value, "name"),
            Text(value, "kind") switch
            {
                "Clip" => AudioBankAssetKind.Clip,
                "Event" => AudioBankAssetKind.Event,
                "SourceGraph" => AudioBankAssetKind.SourceGraph,
                "Snapshot" => AudioBankAssetKind.Snapshot,
                "SurfaceMaterial" => AudioBankAssetKind.SurfaceMaterial,
                _ => throw new JsonException("Unknown bank asset kind."),
            },
            Text(value, "reference")
        );

    internal static AudioVoiceInspection Voice(JsonElement value)
    {
        var status = value.GetProperty("status");
        var loop = value.GetProperty("loop_region");
        return new(
            new AudioVoiceId(value.GetProperty("id").GetUInt32()),
            value.GetProperty("bus").GetUInt32(),
            Float(value, "volume"),
            Float(value, "playback_rate"),
            Float(value, "pan"),
            value.GetProperty("priority").GetByte(),
            new(Read<AudioRenderState>(status.GetProperty("state")), status.GetProperty("dsp_sample").GetUInt64()),
            value.GetProperty("position_seconds").GetDouble(),
            value.GetProperty("played_seconds").GetDouble(),
            Bool(value, "sustaining"),
            value.GetProperty("dropped_markers").GetUInt64(),
            Bool(value, "looping"),
            loop.ValueKind == JsonValueKind.Null
                ? null
                : new AudioLoopRegion(loop.GetProperty("start").GetUInt64(), loop.GetProperty("end").GetUInt64()),
            Read<AudioListenerSelection>(value.GetProperty("listeners")),
            List(value, "sends", Send),
            List(value, "effects", Effect),
            value.GetProperty("graph_inputs").ValueKind == JsonValueKind.Null
                ? null
                : List(value, "graph_inputs", GraphInput),
            value.GetProperty("graph_id").ValueKind == JsonValueKind.Null
                ? null
                : value.GetProperty("graph_id").GetUInt64()
        );
    }

    private static AudioVoiceSend Send(JsonElement value) =>
        new(
            new AudioBusId(value.GetProperty("bus").GetUInt32()),
            Float(value, "level"),
            Text(value, "tap") switch
            {
                "PreFader" => AudioSendTap.PreFader,
                "PostFader" => AudioSendTap.PostFader,
                _ => throw new JsonException("Unknown send tap."),
            }
        );

    private static AudioGraphInterfacePin GraphInput(JsonElement value)
    {
        var signal = value.GetProperty("signal");
        AudioGraphSignal kind =
            AudioGraphSignal.Parse(Text(signal, "type"), () => signal.GetProperty("channels").GetUInt16())
            ?? throw new JsonException("Unknown graph signal.");
        return new(Text(value, "name"), kind, Read<AudioGraphPin>(value.GetProperty("source")));
    }

    internal static AudioBusInspection Bus(JsonElement value)
    {
        var meter = value.GetProperty("meter");
        return new(
            value.GetProperty("id").GetUInt32(),
            Text(value, "path"),
            OptionalId(value, "parent"),
            OptionalId(value, "vca") is { } vca ? new AudioVcaId(vca) : null,
            Float(value, "volume"),
            Bool(value, "muted"),
            Bool(value, "soloed"),
            Bool(value, "paused"),
            new(
                meter.GetProperty("channels").GetUInt32(),
                List(meter, "peak", v => v.GetSingle()),
                List(meter, "rms", v => v.GetSingle())
            ),
            Read<AudioBusCpuCost>(value.GetProperty("cost")),
            List(value, "sends", Send),
            List(value, "effects", Effect)
        );
    }

    private static AudioEffectInspection Effect(JsonElement value)
    {
        var handle = value.GetProperty("handle");
        var target = handle.GetProperty("target");
        var isBus = target.TryGetProperty("Bus", out var id);
        if (!isBus)
            id = target.GetProperty("Voice");
        var effect = new AudioEffect(
            new FfiAudioEffectHandle
            {
                TargetKind = isBus ? (byte)0 : (byte)1,
                TargetId = id.GetUInt32(),
                Slot = handle.GetProperty("slot").GetUInt32(),
                Generation = handle.GetProperty("generation").GetUInt64(),
            }
        );
        var key = value.GetProperty("sidechain");
        var state = value.GetProperty("load_state");
        AudioEffectLoadState load =
            state.ValueKind == JsonValueKind.Object
                ? new AudioEffectLoadState.Failed(Text(state, "Failed"))
                : state.GetString() switch
                {
                    "Ready" => new AudioEffectLoadState.Ready(),
                    "NeedsImpulse" => new AudioEffectLoadState.NeedsImpulse(),
                    "Loading" => new AudioEffectLoadState.Loading(),
                    _ => throw new JsonException("Unknown effect load state."),
                };
        return new(
            effect,
            Read<AudioEffectKind>(value.GetProperty("kind")),
            Bool(value, "bypass"),
            load,
            value.GetProperty("latency_frames").GetUInt64(),
            Read<AudioCpuCost>(value.GetProperty("cost")),
            List(value, "parameters", EffectParameter),
            key.ValueKind == JsonValueKind.Null ? null : new AudioBusId(key.GetUInt32())
        );
    }

    private static AudioEffectParameterInfo Descriptor(JsonElement descriptor)
    {
        var shape = descriptor.GetProperty("shape").EnumerateObject().Single();
        var name = Text(descriptor, "name");
        var data = shape.Value;
        AudioEffectParameterShape parsed = shape.Name switch
        {
            "Float" => new AudioEffectParameterShape.Float(
                Float(data, "min"),
                Float(data, "max"),
                Float(data, "default")
            ),
            "Integer" => new AudioEffectParameterShape.Integer(
                data.GetProperty("min").GetInt32(),
                data.GetProperty("max").GetInt32(),
                data.GetProperty("default").GetInt32()
            ),
            "Boolean" => new AudioEffectParameterShape.Boolean(Bool(data, "default")),
            "Data" => new AudioEffectParameterShape.Data(
                data.GetProperty("max_bytes").GetInt32(),
                Bytes(data.GetProperty("default"))
            ),
            _ => throw new JsonException("Unknown DSP parameter shape."),
        };
        return new(name, parsed);
    }

    private static AudioEffectParameterInspection EffectParameter(JsonElement value)
    {
        var info = Descriptor(value.GetProperty("descriptor"));
        var current = value.GetProperty("value").EnumerateObject().Single();
        AudioEffectParameterValue parameter = current.Name switch
        {
            "Float" => new AudioEffectParameterValue.Float(current.Value.GetSingle()),
            "Integer" => new AudioEffectParameterValue.Integer(current.Value.GetInt32()),
            "Boolean" => new AudioEffectParameterValue.Boolean(current.Value.GetBoolean()),
            "Data" => new AudioEffectParameterValue.Data(Bytes(current.Value)),
            _ => throw new JsonException("Unknown DSP value kind."),
        };
        return new(info, parameter);
    }

    private static byte[] Bytes(JsonElement array) => array.EnumerateArray().Select(v => v.GetByte()).ToArray();

    internal static AudioEventsInspection Events(JsonElement value) =>
        new(List(value, "instances", Event), List(value, "globals", EventParameter));

    private static AudioEventInspection Event(JsonElement value) =>
        new(
            value.GetProperty("id").GetUInt32(),
            Text(value, "name"),
            OptionalText(value, "asset_reference"),
            OptionalId(value, "parent"),
            Text(value, "bus"),
            Read<EventState>(value.GetProperty("state")),
            Float(value, "volume"),
            Float(value, "playback_rate"),
            Bool(value, "paused"),
            Bool(value, "released"),
            value.GetProperty("timeline_position").GetDouble(),
            List(value, "voices", v => new AudioVoiceId(v.GetUInt32())),
            List(value, "retiring_voices", v => new AudioVoiceId(v.GetUInt32())),
            List(value, "parameters", EventParameter),
            List(value, "builtins", Read<AudioBuiltinParameterInspection>),
            OptionalText(value, "error")
        );

    private static AudioEventParameterInspection EventParameter(JsonElement value)
    {
        var definition = value.GetProperty("definition");
        var kind = definition.GetProperty("kind");
        var name = Text(definition, "name");
        AudioEventParameterFlags flags = 0;
        foreach (
            var flag in Text(definition, "flags")
                .Split('|', StringSplitOptions.TrimEntries | StringSplitOptions.RemoveEmptyEntries)
        )
            flags |= flag switch
            {
                "GLOBAL" => AudioEventParameterFlags.Global,
                "READ_ONLY" => AudioEventParameterFlags.ReadOnly,
                "VELOCITY" => AudioEventParameterFlags.Velocity,
                "HOLD_ON_STOP" => AudioEventParameterFlags.HoldOnStop,
                _ => throw new JsonException("Unknown event parameter flag."),
            };
        AudioEventParameterInfo info = Text(kind, "type") switch
        {
            "continuous" => new AudioEventParameterInfo.Continuous(
                name,
                flags,
                Float(kind, "min"),
                Float(kind, "max"),
                Float(kind, "default")
            ),
            "discrete" => new AudioEventParameterInfo.Discrete(
                name,
                flags,
                kind.GetProperty("min").GetInt32(),
                kind.GetProperty("max").GetInt32(),
                kind.GetProperty("default").GetInt32()
            ),
            "labeled" => new AudioEventParameterInfo.Labeled(
                name,
                flags,
                List(kind, "labels", v => v.GetString() ?? throw new JsonException()),
                kind.GetProperty("default").GetUInt32()
            ),
            _ => throw new JsonException("Unknown event parameter kind."),
        };
        return new(info, Float(value, "value"));
    }

    internal static AudioBeatInspection Beat(JsonElement value)
    {
        var signature = value.GetProperty("signature");
        return new(
            value.GetProperty("bpm").GetDouble(),
            value.GetProperty("beat").GetDouble(),
            signature[0].GetByte(),
            signature[1].GetByte(),
            value.GetProperty("ticks_per_quarter_note").GetUInt16(),
            value.GetProperty("origin_sample").GetUInt64(),
            List(value, "tempo_map", Read<AudioTempoSegmentInspection>)
        );
    }

    internal static AudioInputInspection Input(JsonElement value) =>
        new(
            Read<AudioInputPermission>(value.GetProperty("permission")),
            OptionalText(value, "error"),
            List(value, "sessions", Read<AudioInputSessionInspection>)
        );

    internal static AudioProcessorsInspection Processors(JsonElement value) =>
        new(
            List(value, "factories", item => new AudioProcessorInspection(
                item.GetProperty("id").GetUInt64(),
                Text(item, "name"),
                Read<AudioProcessorKind>(item.GetProperty("kind")),
                item.GetProperty("live_instances").GetUInt64(),
                item.GetProperty("fault_count").GetUInt64(),
                List(item, "parameters", Descriptor)
            )),
            List(value, "plugins", item => new AudioPluginInspection(
                item.GetProperty("id").GetUInt64(),
                Text(item, "name"),
                Text(item, "path"),
                List(item, "processors", id => id.GetUInt64())
            ))
        );
}
