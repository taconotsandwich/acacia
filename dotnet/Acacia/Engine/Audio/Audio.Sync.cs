namespace Acacia.Engine.Audio;

public static partial class Audio
{
    /// <summary>Registers a game object. Throws once the owner budget is reached.</summary>
    public static unsafe AudioOwnerId RegisterOwner()
    {
        ulong owner;
        AudioInterop.Check(
            NativeMethods.acacia_audio_sync_register_owner((IntPtr)(&owner)),
            "Audio owner registration failed"
        );
        return new(owner);
    }

    /// <summary>Releases a game object. Its playing instances fall back to the global value.</summary>
    public static void ReleaseOwner(AudioOwnerId owner)
    {
        AudioInterop.Check(NativeMethods.acacia_audio_sync_release_owner(owner.Value), "Audio owner release failed");
    }

    public static bool IsOwnerLive(AudioOwnerId owner) => NativeMethods.acacia_audio_sync_owner_live(owner.Value) != 0;

    public static void SetOwnerBudget(int budget)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(budget);
        AudioInterop.Check(
            NativeMethods.acacia_audio_sync_set_owner_budget((uint)budget),
            "Audio owner budget change failed"
        );
    }

    public static void SetEventOwner(AudioEventInstance instance, AudioOwnerId owner)
    {
        ArgumentNullException.ThrowIfNull(instance);
        AudioInterop.Check(
            NativeMethods.acacia_audio_sync_set_event_owner(instance.NativeId, owner.Value),
            "Audio event owner change failed"
        );
    }

    public static unsafe void SetOwnerParameter(AudioOwnerId owner, string name, float value)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_sync_set_owner_parameter(owner.Value, (IntPtr)data, bytes.Length, value),
                "Audio owner parameter change failed"
            );
    }

    public static unsafe float GetOwnerParameter(AudioOwnerId owner, string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* data = bytes)
            return NativeMethods.acacia_audio_sync_get_owner_parameter(owner.Value, (IntPtr)data, bytes.Length);
    }

    public static unsafe void ClearOwnerParameter(AudioOwnerId owner, string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_sync_clear_owner_parameter(owner.Value, (IntPtr)data, bytes.Length),
                "Audio owner parameter clear failed"
            );
    }

    /// <summary>Registers a state group from its JSON form. Registering a known name replaces its definition.</summary>
    public static unsafe void RegisterStateGroup(string json)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(json, nameof(json));
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_sync_register_state_group((IntPtr)data, bytes.Length),
                "Audio state group registration failed"
            );
    }

    /// <summary>Forgets a state group. Its snapshot fades out over the default transition.</summary>
    public static unsafe void UnregisterStateGroup(string group)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(group, nameof(group));
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_sync_unregister_state_group((IntPtr)data, bytes.Length),
                "Audio state group removal failed"
            );
    }

    /// <summary>Asks for a state. The next game sync tick moves the mix there once its snapshot has loaded.</summary>
    public static unsafe void SetState(string group, string state)
    {
        byte[] groupBytes = RuntimeReferenceGuards.GetUtf8Bytes(group, nameof(group));
        byte[] stateBytes = RuntimeReferenceGuards.GetUtf8Bytes(state, nameof(state));
        fixed (
            byte* groupData = groupBytes,
                stateData = stateBytes
        )
            AudioInterop.Check(
                NativeMethods.acacia_audio_sync_set_state(
                    (IntPtr)groupData,
                    groupBytes.Length,
                    (IntPtr)stateData,
                    stateBytes.Length
                ),
                "Audio state change failed"
            );
    }

    /// <summary>The state the game last asked for.</summary>
    public static unsafe string GetState(string group)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(group, nameof(group));
        return AudioInterop.ReadText(0, (_, buffer, capacity) =>
        {
            fixed (byte* data = bytes)
                return NativeMethods.acacia_audio_sync_get_state((IntPtr)data, bytes.Length, buffer, capacity);
        });
    }

    /// <summary>Why a group cannot reach its requested state, or an empty string.</summary>
    public static unsafe string GetStateError(string group)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(group, nameof(group));
        return AudioInterop.ReadText(0, (_, buffer, capacity) =>
        {
            fixed (byte* data = bytes)
                return NativeMethods.acacia_audio_sync_get_state_error((IntPtr)data, bytes.Length, buffer, capacity);
        });
    }

    /// <summary>Replaces the project table of bus bindings from its JSON form.</summary>
    public static unsafe void SetBusBindings(string json)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(json, nameof(json));
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_sync_set_bus_bindings((IntPtr)data, bytes.Length),
                "Audio bus binding table was refused"
            );
    }

    /// <summary>Why a bus binding cannot reach its target, or an empty string.</summary>
    public static unsafe string GetBusBindingError(int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        return AudioInterop.ReadText((uint)index, (id, buffer, capacity) =>
            NativeMethods.acacia_audio_sync_get_bus_binding_error(id, buffer, capacity)
        );
    }

    /// <summary>Why a bus meter cannot read its bus, or an empty string.</summary>
    public static unsafe string GetBusMeterError(int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        return AudioInterop.ReadText((uint)index, (id, buffer, capacity) =>
            NativeMethods.acacia_audio_sync_get_bus_meter_error(id, buffer, capacity)
        );
    }
}
