namespace Acacia.Engine;

public readonly record struct AudioRecordedClip(AssetHandle<AudioClipAsset> Clip, AudioRecordingStatus Status);
