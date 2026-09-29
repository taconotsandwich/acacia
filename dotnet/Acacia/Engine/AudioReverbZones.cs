namespace Acacia.Engine;

public readonly record struct AudioReverbZone(ulong Id)
{
    public unsafe AudioReverbZoneOptions Settings
    {
        get
        {
            RequireHandle();
            FfiAudioReverbZone value;
            AudioInterop.Check(NativeMethods.acacia_audio_reverb_zone_get(Id, (IntPtr)(&value)), "Reverb zone read failed");
            return AudioReverbZoneOptions.FromNative(value);
        }
        set
        {
            FfiAudioReverbZone native = value.ToNative();
            RequireHandle();
            AudioInterop.Check(NativeMethods.acacia_audio_reverb_zone_set(Id, (IntPtr)(&native)), "Reverb zone update failed");
        }
    }

    public void Remove()
    {
        RequireHandle();
        AudioInterop.Check(NativeMethods.acacia_audio_reverb_zone_remove(Id), "Reverb zone removal failed");
    }

    private void RequireHandle()
    {
        if (Id == 0)
            throw new InvalidOperationException("Reverb zone handle is empty.");
    }
}

public static partial class Audio
{
    public static unsafe AudioReverbZone AddReverbZone(AudioReverbZoneOptions options)
    {
        FfiAudioReverbZone value = options.ToNative();
        ulong id;
        AudioInterop.Check(NativeMethods.acacia_audio_reverb_zone_create((IntPtr)(&value), (IntPtr)(&id)), "Reverb zone creation failed");
        return new AudioReverbZone(id);
    }

    public static unsafe IReadOnlyList<AudioReverbZone> ReverbZones
    {
        get
        {
            ulong* ids = stackalloc ulong[64];
            uint count;
            AudioInterop.Check(NativeMethods.acacia_audio_reverb_zone_list((IntPtr)ids, 64, (IntPtr)(&count)), "Reverb zone list read failed");
            var result = new AudioReverbZone[checked((int)count)];
            for (int index = 0; index < result.Length; index++)
                result[index] = new AudioReverbZone(ids[index]);
            return result;
        }
    }
}

public readonly partial struct AudioVoice
{
    public unsafe float ReverbLevel
    {
        get
        {
            ThrowIfInvalid();
            float value;
            AudioInterop.Check(NativeMethods.acacia_audio_voice_get_reverb_level(Id.NativeValue, (IntPtr)(&value)), "Voice reverb level read failed");
            return value;
        }
        set
        {
            AudioGuards.RequireNonNegative(value, nameof(value));
            ThrowIfInvalid();
            AudioInterop.Check(NativeMethods.acacia_audio_voice_set_reverb_level(Id.NativeValue, value), "Voice reverb level update failed");
        }
    }
}
