using System.Text.Json;

namespace Acacia.Engine;

public readonly record struct AudioLiveTarget
{
    public AudioEffectTargetKind Kind { get; }
    internal uint NativeId { get; }
    public AudioBusId? Bus => Kind == AudioEffectTargetKind.Bus ? new(NativeId) : null;
    public AudioVoiceId? Voice => Kind == AudioEffectTargetKind.Voice ? AudioVoiceId.FromNative(NativeId) : null;
    public AudioLiveTarget(AudioBusId bus) { Kind = AudioEffectTargetKind.Bus; NativeId = bus.Value; }
    public AudioLiveTarget(AudioVoiceId voice) { Kind = AudioEffectTargetKind.Voice; NativeId = voice.NativeValue; }
}

public abstract record AudioLiveCommand
{
    private AudioLiveCommand() { }
    public sealed record Inspect : AudioLiveCommand;
    public sealed record Edit(ulong Runtime, AudioLiveEdit Operation) : AudioLiveCommand;
}

public abstract record AudioLiveEdit
{
    private AudioLiveEdit() { }
    public sealed record GraphDefinition : AudioLiveEdit
    {
        public AudioVoiceId Voice { get; }
        public ulong GraphId { get; }
        public JsonElement Definition { get; }
        public AudioSourceGraphOptions Options { get; }
        public ulong At { get; }
        public AudioFade Fade { get; }

        /// <summary>Replace the inspected graph using clips and impulse responses from the runtime's loaded banks.</summary>
        public GraphDefinition(AudioVoiceId voice, ulong graphId, AudioSourceGraphDefinition definition,
            ulong at = 0, AudioFade fade = default, AudioSourceGraphOptions? options = null)
        {
            ArgumentNullException.ThrowIfNull(definition);
            Options = options ?? new AudioSourceGraphOptions();
            Options.Validate();
            AudioGuards.RequireFade(fade, nameof(fade));
            Voice = voice; GraphId = graphId; At = at; Fade = fade;
            Definition = definition.CopyJson();
        }
    }
    public sealed record MasterVolume(float Volume) : AudioLiveEdit;
    public sealed record ClockPause(bool Paused) : AudioLiveEdit;
    public sealed record VoiceVolume(AudioVoiceId Voice, float Volume, AudioFade Fade = default) : AudioLiveEdit;
    public sealed record VoiceRate(AudioVoiceId Voice, float PlaybackRate) : AudioLiveEdit;
    public sealed record VoicePan(AudioVoiceId Voice, float Pan) : AudioLiveEdit;
    public sealed record VoicePause(AudioVoiceId Voice, bool Paused) : AudioLiveEdit;
    public sealed record VoiceStop(AudioVoiceId Voice, AudioFade Fade = default) : AudioLiveEdit;
    public sealed record VoiceSeek(AudioVoiceId Voice, float Seconds) : AudioLiveEdit;
    public sealed record VoiceLoop(AudioVoiceId Voice, bool Looping) : AudioLiveEdit;
    public sealed record VoiceKeyOff(AudioVoiceId Voice) : AudioLiveEdit;
    public sealed record BusVolume(uint Bus, float Volume, AudioFade Fade = default) : AudioLiveEdit;
    public sealed record BusMute(uint Bus, bool Muted) : AudioLiveEdit;
    public sealed record BusSolo(uint Bus, bool Soloed) : AudioLiveEdit;
    public sealed record BusPause(uint Bus, bool Paused) : AudioLiveEdit;
    public sealed record BusSend(uint Source, uint Target, float Level, bool PreFader = false) : AudioLiveEdit;
    public sealed record VcaVolume(uint Vca, float Volume, AudioFade Fade = default) : AudioLiveEdit;
    public sealed record EffectParameter(AudioEffect Effect, uint Index, AudioEffectValue Value) : AudioLiveEdit;
    public sealed record EffectBypass(AudioEffect Effect, bool Bypass) : AudioLiveEdit;
    public sealed record EffectMove(AudioEffect Effect, uint Position) : AudioLiveEdit;
    public sealed record EffectRemove(AudioEffect Effect) : AudioLiveEdit;
    public sealed record EffectAdd : AudioLiveEdit
    {
        public AudioLiveTarget Target { get; }
        public JsonElement Config { get; }
        /// <summary>Use the built-in effect's defaults; parameter edits can follow creation.</summary>
        public EffectAdd(AudioLiveTarget target, AudioEffectType type)
        {
            EnumGuards.ThrowIfUndefined(type, nameof(type));
            if (type == AudioEffectType.Custom) throw new ArgumentException("Custom effects require a registered factory.", nameof(type));
            Target = target;
            using var document = JsonDocument.Parse("{\"type\":\"" + type + "\"" +
                (type == AudioEffectType.ConvolutionReverb ? ",\"ir\":\"\"}" : "}"));
            Config = document.RootElement.Clone();
        }
        /// <summary>Owned JSON matching the runtime DspEffectConfig, including construction-time parameters.</summary>
        public EffectAdd(AudioLiveTarget target, JsonElement config)
        {
            if (config.ValueKind != JsonValueKind.Object) throw new ArgumentException("Effect configuration must be an object.", nameof(config));
            Target = target; Config = config.Clone();
        }
    }
    public sealed record EventStart(uint Event, AudioQuantization Quantization = default) : AudioLiveEdit;
    public sealed record EventStop(uint Event, AudioFade Fade = default) : AudioLiveEdit;
    public sealed record EventVolume(uint Event, float Volume) : AudioLiveEdit;
    public sealed record EventRate(uint Event, float PlaybackRate) : AudioLiveEdit;
    public sealed record EventPause(uint Event, bool Paused) : AudioLiveEdit;
    public sealed record EventSeek(uint Event, double Seconds) : AudioLiveEdit;
    public sealed record EventKeyOff(uint Event) : AudioLiveEdit;
    public sealed record EventParameter(uint Event, string Name, float Value) : AudioLiveEdit;
    public sealed record EventLabel(uint Event, string Name, string Label) : AudioLiveEdit;
    public sealed record GlobalParameter(string Name, float Value) : AudioLiveEdit;
    public sealed record Tempo(double Bpm) : AudioLiveEdit;
    public sealed record GraphValue(AudioVoiceId Voice, ulong GraphId, string Name, AudioGraphValue Value, ulong At) : AudioLiveEdit;
    public sealed record GraphTrigger(AudioVoiceId Voice, ulong GraphId, string Name, ulong At) : AudioLiveEdit;
}

public sealed record AudioLiveRequest(ulong Id, string Token, AudioLiveCommand Command)
{
    public const int MaximumBytes = 256 * 1024;
    public byte[] ToJson() => AudioLiveCodec.Write(this);
    public override string ToString() => $"AudioLiveRequest {{ Id = {Id}, Command = {Command} }}";
}

public enum AudioLiveErrorCode { Unauthorized, StaleRuntime, InvalidRequest, QueueFull }

public abstract record AudioLiveOutcome
{
    private AudioLiveOutcome() { }
    public sealed record Snapshot(AudioInspection Inspection) : AudioLiveOutcome;
    /// <summary>Accepted by the control API; rendering may not have applied it yet.</summary>
    public sealed record Applied(AudioEffect? AddedEffect = null) : AudioLiveOutcome;
    public sealed record Error(AudioLiveErrorCode Code, string Message) : AudioLiveOutcome;
}

public sealed record AudioLiveResponse(ulong Id, ulong Runtime, AudioLiveOutcome Outcome)
{
    public static AudioLiveResponse FromJson(ReadOnlySpan<byte> bytes) => AudioLiveCodec.Read(bytes);
}
