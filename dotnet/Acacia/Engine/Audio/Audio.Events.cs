namespace Acacia.Engine.Audio;

public static partial class Audio
{
    public static unsafe AudioEventInstance CreateEvent(AudioEventAsset asset)
    {
        ArgumentNullException.ThrowIfNull(asset);
        RuntimeReferenceGuards.RequireAssetId(asset.Id, nameof(asset));
        uint id;
        AudioInterop.Check(
            NativeMethods.acacia_audio_event_create(asset.Handle, (IntPtr)(&id)),
            "Audio event creation failed"
        );
        var instance = new AudioEventInstance(id, asset.Id);
        AudioEventDispatcher.Register(instance);
        return instance;
    }

    /// <summary>
    /// Run <paramref name="callback"/> when an instance of <paramref name="eventAsset"/> asks for its programmer
    /// clip. Dispose the result to stop.
    /// </summary>
    public static IDisposable RegisterProgrammerCallback(
        AssetRef<AudioEventAsset> eventAsset,
        Action<AudioEventInstance> callback
    ) => AudioEventDispatcher.RegisterProgrammer(eventAsset.Id, callback);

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

    public static unsafe void SetGlobalParameter(AudioParameter parameter, float value)
    {
        byte[] bytes = parameter.Utf8();
        AudioGuards.RequireParameter(float.IsFinite(value), "event", "parameter must be finite");
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_set_global_parameter((IntPtr)data, bytes.Length, value),
                "Audio global parameter change failed"
            );
    }

    public static unsafe float GetGlobalParameter(AudioParameter parameter)
    {
        byte[] bytes = parameter.Utf8();
        fixed (byte* data = bytes)
            return AudioEventInstance.RequireFinite(
                NativeMethods.acacia_audio_get_global_parameter((IntPtr)data, bytes.Length)
            );
    }
}
