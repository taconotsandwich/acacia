using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal readonly record struct AudioLiveTarget
{
    public AudioEffectTargetKind Kind { get; }
    internal uint NativeId { get; }
    public AudioBusId? Bus => Kind == AudioEffectTargetKind.Bus ? new(NativeId) : null;
    public AudioVoiceId? Voice => Kind == AudioEffectTargetKind.Voice ? AudioVoiceId.FromNative(NativeId) : null;

    public AudioLiveTarget(AudioBusId bus)
    {
        Kind = AudioEffectTargetKind.Bus;
        NativeId = bus.Value;
    }

    public AudioLiveTarget(AudioVoiceId voice)
    {
        Kind = AudioEffectTargetKind.Voice;
        NativeId = voice.NativeValue;
    }
}
