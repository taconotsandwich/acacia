namespace Acacia.Engine.Audio;

public readonly record struct AudioVoiceSend(AudioBusId Bus, float Level, bool PreFader = false);
