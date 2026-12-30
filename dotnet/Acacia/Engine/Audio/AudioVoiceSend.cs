namespace Acacia.Engine.Audio;

internal readonly record struct AudioVoiceSend(AudioBusId Bus, float Level, bool PreFader = false);
