namespace Acacia.Engine.Audio;

public static partial class Audio
{
    public static unsafe AudioEventInstance CreateEvent(AudioEventAsset asset)
    {
        ArgumentNullException.ThrowIfNull(asset);
        RuntimeReferenceGuards.RequireAssetId(asset.Id, nameof(asset));
        string path = Assets.GetPath(asset.Id) ?? asset.Id.ToString();
        uint id;
        AudioInterop.Check(
            NativeMethods.acacia_audio_event_create(asset.Handle, (IntPtr)(&id)),
            "Audio event creation failed"
        );
        var instance = new AudioEventInstance(id, path);
        AudioEventDispatcher.Register(instance);
        return instance;
    }

    public static IDisposable RegisterProgrammerCallback(string eventPath, Action<AudioEventInstance> callback) =>
        AudioEventDispatcher.RegisterProgrammer(eventPath, callback);

    public static AudioEventInstance PlayEvent(AudioEventAsset asset, in AudioEventPlayOptions options = default)
    {
        options.Validate();
        var instance = CreateEvent(asset);
        try
        {
            if (options.Listeners is { } listeners)
                instance.Listeners = listeners;
            if (options.Volume is { } volume)
                instance.Volume = volume;
            if (options.PlaybackRate is { } playbackRate)
                instance.PlaybackRate = playbackRate;
            instance.ConcurrencyOwner = options.ConcurrencyOwner;
            if (options.TimeStretch is { } timeStretch)
                instance.TimeStretch = timeStretch;
            if (options.Placement is { } placement)
                instance.SetPlacement(placement);
            instance.Start(options.Quantize);
            return instance;
        }
        catch
        {
            instance.Dispose();
            throw;
        }
    }

    public static unsafe void SetGlobalParameter(string name, float value)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_set_global_parameter((IntPtr)data, bytes.Length, value),
                "Audio global parameter change failed"
            );
    }

    public static unsafe float GetGlobalParameter(string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* data = bytes)
            return AudioEventInstance.RequireFinite(
                NativeMethods.acacia_audio_get_global_parameter((IntPtr)data, bytes.Length)
            );
    }
}
