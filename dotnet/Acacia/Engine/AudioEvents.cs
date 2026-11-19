using System.Numerics;

namespace Acacia.Engine;

public readonly record struct AudioEventPlayOptions
{
    public AudioListenerSelection? Listeners { get; init; }
    public float? Volume { get; init; }
    public float? PlaybackRate { get; init; }
    public AudioTimeStretchOptions? TimeStretch { get; init; }
    public ulong ConcurrencyOwner { get; init; }
    public Quantization Quantize { get; init; }
    public byte? QuantizeBeatMultiple { get; init; }

    internal void Validate()
    {
        Listeners?.Validate();
        if (Volume is { } volume)
            AudioGuards.RequireNonNegative(volume, nameof(Volume));
        if (PlaybackRate is { } playbackRate)
            AudioGuards.RequirePositive(playbackRate, nameof(PlaybackRate));
        AudioClock.Validate(Quantize, QuantizeBeatMultiple ?? 1);
        TimeStretch?.Validate();
    }
}

public static partial class Audio
{
    public static unsafe AudioEventInstance CreateEvent(AudioEventAsset asset)
    {
        ArgumentNullException.ThrowIfNull(asset);
        RuntimeReferenceGuards.RequireAssetId(asset.Id, nameof(asset));
        string path = Assets.GetPath(asset.Id) ?? asset.Id.ToString();
        uint id;
        AudioInterop.Check(NativeMethods.acacia_audio_event_create(asset.Handle, (IntPtr)(&id)), "Audio event creation failed");
        var instance = new AudioEventInstance(id, path);
        AudioEventDispatcher.Register(instance);
        return instance;
    }

    public static IDisposable RegisterProgrammerCallback(string eventPath, Action<AudioEventInstance> callback)
        => AudioEventDispatcher.RegisterProgrammer(eventPath, callback);

    public static AudioEventInstance PlayEvent(AudioEventAsset asset, in AudioEventPlayOptions options = default)
        => PlayEventCore(asset, options, null);

    public static AudioEventInstance PlayEventAt3D(AudioEventAsset asset, Vector3 position, in AudioEventPlayOptions options = default)
    {
        RuntimeReferenceGuards.RequireFiniteComponents(position, nameof(position));
        return PlayEventCore(asset, options, instance => instance.SetPosition3D(position));
    }

    public static AudioEventInstance PlayEventAt2D(AudioEventAsset asset, Vector2 position, in AudioEventPlayOptions options = default)
    {
        RuntimeReferenceGuards.RequireFiniteComponents(position, nameof(position));
        return PlayEventCore(asset, options, instance => instance.SetPosition2D(position));
    }

    public static AudioEventInstance PlayEventAttached3D(AudioEventAsset asset, EntityRef target, in AudioEventPlayOptions options = default)
        => PlayEventCore(asset, options, instance => instance.Attach(target, 3));

    public static AudioEventInstance PlayEventAttached2D(AudioEventAsset asset, EntityRef target, in AudioEventPlayOptions options = default)
        => PlayEventCore(asset, options, instance => instance.Attach(target, 2));

    public static unsafe void SetGlobalParameter(string name, float value)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_set_global_parameter((IntPtr)data, bytes.Length, value), "Audio global parameter change failed");
    }

    public static unsafe float GetGlobalParameter(string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* data = bytes)
            return AudioEventInstance.RequireFinite(NativeMethods.acacia_audio_get_global_parameter((IntPtr)data, bytes.Length));
    }

    private static AudioEventInstance PlayEventCore(AudioEventAsset asset, in AudioEventPlayOptions options, Action<AudioEventInstance>? place)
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
            place?.Invoke(instance);
            instance.Start(options.Quantize, options.QuantizeBeatMultiple ?? 1);
            return instance;
        }
        catch
        {
            instance.Dispose();
            throw;
        }
    }
}
