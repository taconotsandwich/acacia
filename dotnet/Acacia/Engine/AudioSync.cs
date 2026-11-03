namespace Acacia.Engine;

public static partial class Audio
{
    /// <summary>Registers a game object. Throws once the owner budget is reached.</summary>
    public static unsafe ulong RegisterOwner()
    {
        ulong owner;
        AudioInterop.Check(NativeMethods.acacia_audio_sync_register_owner((IntPtr)(&owner)), "Audio owner registration failed");
        return owner;
    }

    /// <summary>Releases a game object. Its playing instances fall back to the global value.</summary>
    public static void ReleaseOwner(ulong owner)
    {
        AudioInterop.Check(NativeMethods.acacia_audio_sync_release_owner(owner), "Audio owner release failed");
    }

    public static bool IsOwnerLive(ulong owner) => NativeMethods.acacia_audio_sync_owner_live(owner) != 0;

    public static void SetOwnerBudget(uint budget)
    {
        AudioInterop.Check(NativeMethods.acacia_audio_sync_set_owner_budget(budget), "Audio owner budget change failed");
    }

    public static void SetEventOwner(AudioEventInstance instance, ulong owner)
    {
        ArgumentNullException.ThrowIfNull(instance);
        AudioInterop.Check(NativeMethods.acacia_audio_sync_set_event_owner(instance.Id, owner), "Audio event owner change failed");
    }

    public static unsafe void SetOwnerParameter(ulong owner, string name, float value)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_sync_set_owner_parameter(owner, (IntPtr)data, bytes.Length, value), "Audio owner parameter change failed");
    }

    public static unsafe float GetOwnerParameter(ulong owner, string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* data = bytes)
            return NativeMethods.acacia_audio_sync_get_owner_parameter(owner, (IntPtr)data, bytes.Length);
    }

    public static unsafe void ClearOwnerParameter(ulong owner, string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_sync_clear_owner_parameter(owner, (IntPtr)data, bytes.Length), "Audio owner parameter clear failed");
    }
}
