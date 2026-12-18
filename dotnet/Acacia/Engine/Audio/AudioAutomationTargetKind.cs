namespace Acacia.Engine.Audio;

public enum AudioAutomationTargetKind : byte
{
    VoiceGain,
    VoicePan,
    BusGain,
    VoiceSend,
    BusSend,
    VoiceEffectParameter,
    BusEffectParameter,
    VoiceTransposition,
}
