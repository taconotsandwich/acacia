namespace Acacia.Engine;

public static partial class Audio
{
    /// <summary>Asks the music an instance plays for the stinger of a named trigger. Throws when the instance is not playing or no stinger table in it has the trigger.</summary>
    public static unsafe void PostMusicTrigger(AudioEventInstance instance, string trigger)
    {
        ArgumentNullException.ThrowIfNull(instance);
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(trigger, nameof(trigger));
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_music_post_trigger(instance.Id, (IntPtr)data, bytes.Length), "Audio music trigger failed");
    }
}
