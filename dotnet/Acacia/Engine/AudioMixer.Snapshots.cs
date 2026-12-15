namespace Acacia.Engine;

public static partial class AudioMixer
{
    public static void RegisterSnapshot(AudioSnapshotAsset snapshot)
    {
        ArgumentNullException.ThrowIfNull(snapshot);
        RuntimeReferenceGuards.RequireAssetId(snapshot.Id, nameof(snapshot));
        AudioInterop.Check(
            NativeMethods.acacia_audio_snapshot_register(snapshot.Handle),
            "Audio snapshot registration failed"
        );
    }

    public static void ActivateSnapshot(AudioSnapshotAsset snapshot, AudioFade? fade = null)
    {
        ArgumentNullException.ThrowIfNull(snapshot);
        AudioFade transition = fade ?? AudioFade.Linear(snapshot.FadeInSeconds);
        AudioGuards.RequireFade(transition, nameof(fade));
        string name = snapshot.Name;
        RegisterSnapshot(snapshot);
        ActivateSnapshot(name, transition);
    }

    public static void ActivateSnapshot(string name, float fadeSeconds = 0.5f) =>
        ActivateSnapshot(name, AudioFade.Linear(fadeSeconds));

    public static unsafe void ActivateSnapshot(string name, AudioFade fade)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        AudioGuards.RequireFade(fade, nameof(fade));
        uint milliseconds = AudioVoice.SecondsToMilliseconds(fade.Seconds);
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_snapshot_activate(
                    (IntPtr)data,
                    bytes.Length,
                    milliseconds,
                    (byte)fade.Shape
                ),
                "Audio snapshot activation failed"
            );
    }

    public static void DeactivateSnapshot(string name, float fadeSeconds = 0.5f) =>
        DeactivateSnapshot(name, AudioFade.Linear(fadeSeconds));

    public static unsafe void DeactivateSnapshot(string name, AudioFade fade)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        AudioGuards.RequireFade(fade, nameof(fade));
        uint milliseconds = AudioVoice.SecondsToMilliseconds(fade.Seconds);
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_snapshot_deactivate(
                    (IntPtr)data,
                    bytes.Length,
                    milliseconds,
                    (byte)fade.Shape
                ),
                "Audio snapshot deactivation failed"
            );
    }

    public static unsafe bool IsSnapshotActive(string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* data = bytes)
            return AudioInterop.ReadBool(
                NativeMethods.acacia_audio_snapshot_is_active((IntPtr)data, bytes.Length),
                "Audio snapshot state read failed"
            );
    }
}
