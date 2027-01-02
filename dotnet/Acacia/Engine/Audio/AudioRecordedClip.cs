namespace Acacia.Engine.Audio;

public readonly record struct AudioRecordedClip(RuntimeAudioClip Clip, AudioRecordingStatus Status);
