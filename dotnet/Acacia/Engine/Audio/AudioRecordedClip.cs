namespace Acacia.Engine.Audio;

public readonly record struct AudioRecordedClip(AssetHandle<AudioClipAsset> Clip, AudioRecordingStatus Status);
