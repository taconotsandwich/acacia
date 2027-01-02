using System.Text.Json;
using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal abstract record AudioLiveEdit
{
    public const int MaximumEditBytes = 256 * 1024;

    private AudioLiveEdit() { }

    public sealed record GraphDefinition : AudioLiveEdit
    {
        public AudioVoiceId Voice { get; }
        public ulong GraphId { get; }
        public JsonElement Definition { get; }
        public AudioSourceGraphOptions Options { get; }
        public ulong At { get; }
        public AudioFade Fade { get; }

        /// <summary>
        /// Replace the inspected graph using clips and impulse responses from the runtime's loaded banks.
        /// </summary>
        public GraphDefinition(
            AudioVoiceId voice,
            ulong graphId,
            AudioSourceGraphDefinition definition,
            ulong at = 0,
            AudioFade fade = default,
            AudioSourceGraphOptions? options = null
        )
        {
            ArgumentNullException.ThrowIfNull(definition);
            Options = options ?? new AudioSourceGraphOptions();
            Options.Validate();
            _ = AudioGuards.FadeMilliseconds(fade, nameof(fade));
            Voice = voice;
            GraphId = graphId;
            At = at;
            Fade = fade;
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

    public sealed record BusSend(uint Source, uint Target, float Level, AudioSendTap Tap = AudioSendTap.PostFader)
        : AudioLiveEdit;

    public sealed record VcaVolume(AudioVcaId Vca, float Volume, AudioFade Fade = default) : AudioLiveEdit;

    public sealed record EffectParameter(AudioEffect Effect, uint Index, AudioEffectParameterValue Value)
        : AudioLiveEdit;

    public sealed record EffectBypass(AudioEffect Effect, bool Bypass) : AudioLiveEdit;

    public sealed record EffectMove(AudioEffect Effect, uint Position) : AudioLiveEdit;

    public sealed record EffectRemove(AudioEffect Effect) : AudioLiveEdit;

    public sealed record EffectAdd : AudioLiveEdit
    {
        public AudioEffectTargetKind Target { get; }
        public JsonElement Config { get; }

        /// <summary>Use the built-in effect's defaults; parameter edits can follow creation.</summary>
        public EffectAdd(AudioEffectTargetKind target, AudioEffectKind kind)
        {
            EnumGuards.ThrowIfUndefined(kind, nameof(kind));
            if (kind == AudioEffectKind.Custom)
                throw new ArgumentException("Custom effects require a registered factory.", nameof(kind));
            Target = target;
            using var document = JsonDocument.Parse(
                "{\"type\":\"" + kind + "\"" + (kind == AudioEffectKind.ConvolutionReverb ? ",\"ir\":\"\"}" : "}")
            );
            Config = document.RootElement.Clone();
        }

        /// <summary>Owned JSON matching the runtime AudioEffect, including construction-time parameters.</summary>
        public EffectAdd(AudioEffectTargetKind target, JsonElement config)
        {
            if (config.ValueKind != JsonValueKind.Object)
                throw new ArgumentException("Effect configuration must be an object.", nameof(config));
            Target = target;
            Config = config.Clone();
        }
    }

    public sealed record EventStart(uint Event, Quantization Quantization = default) : AudioLiveEdit;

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

    public sealed record GraphValue(AudioVoiceId Voice, ulong GraphId, string Name, AudioGraphValue Value, ulong At)
        : AudioLiveEdit;

    public sealed record GraphTrigger(AudioVoiceId Voice, ulong GraphId, string Name, ulong At) : AudioLiveEdit;
}
