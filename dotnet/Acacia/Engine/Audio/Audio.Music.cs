namespace Acacia.Engine.Audio;

public static partial class Audio
{
    /// <summary>
    /// Asks the music an instance plays for the stinger of a named trigger. Throws when the instance is not playing or
    /// no stinger table in it has the trigger.
    /// </summary>
    public static unsafe void PostMusicTrigger(AudioEventInstance instance, string trigger)
    {
        ArgumentNullException.ThrowIfNull(instance);
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(trigger, nameof(trigger));
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_music_post_trigger(instance.Id, (IntPtr)data, bytes.Length),
                "Audio music trigger failed"
            );
    }

    /// <summary>
    /// Reads what a named trigger has done on an instance since it started. A trigger never posted reads as the default
    /// status.
    /// </summary>
    public static unsafe AudioMusicTriggerStatus GetMusicTriggerStatus(AudioEventInstance instance, string trigger)
    {
        ArgumentNullException.ThrowIfNull(instance);
        uint id = instance.Id;
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(trigger, nameof(trigger));
        FfiAudioMusicTriggerStatus value;
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_music_get_trigger_status(id, (IntPtr)data, bytes.Length, (IntPtr)(&value)),
                "Audio music trigger status read failed"
            );
        string? error = !AudioInterop.ReadBool(value.HasError, "Invalid music trigger error state")
            ? null
            : AudioInterop.ReadText(0, (_, buffer, capacity) =>
            {
                fixed (byte* data = bytes)
                    return NativeMethods.acacia_audio_music_get_trigger_error(
                        id,
                        (IntPtr)data,
                        bytes.Length,
                        buffer,
                        capacity
                    );
            });
        return new(
            AudioInterop.ReadBool(value.Pending, "Invalid music trigger pending state"),
            AudioInterop.ReadBool(value.HasLastStart, "Invalid music trigger start state")
                ? value.LastStartSample
                : null,
            error
        );
    }
}
