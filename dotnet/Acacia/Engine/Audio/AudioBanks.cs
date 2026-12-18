namespace Acacia.Engine.Audio;

public static class AudioBanks
{
    public static unsafe AudioBank Create(string name)
    {
        byte[] utf8 = Name(name);
        ulong id;
        fixed (byte* text = utf8)
            AudioInterop.Check(
                NativeMethods.acacia_audio_bank_create((IntPtr)text, utf8.Length, (IntPtr)(&id)),
                "Audio bank creation failed"
            );
        return new(id);
    }

    public static unsafe IReadOnlyList<AudioBank> List()
    {
        ulong* ids = stackalloc ulong[128];
        uint count;
        AudioInterop.Check(
            NativeMethods.acacia_audio_bank_list((IntPtr)ids, 128, (IntPtr)(&count)),
            "Audio bank listing failed"
        );
        var banks = new AudioBank[count];
        for (int index = 0; index < banks.Length; index++)
            banks[index] = new(ids[index]);
        return Array.AsReadOnly(banks);
    }

    /// <summary>Unload unpinned banks in least-recently-used order. Returns the resident
    /// sample bytes remaining, which can exceed the target while external handles or voices retain data.</summary>
    public static unsafe ulong Trim(ulong targetBytes)
    {
        FfiAudioSampleMemory value;
        AudioInterop.Check(
            NativeMethods.acacia_audio_bank_trim(targetBytes, (IntPtr)(&value)),
            "Audio bank trim failed"
        );
        return AudioSampleMemory.FromNative(value).ResidentBytes;
    }

    internal static byte[] Name(string value)
    {
        ArgumentException.ThrowIfNullOrEmpty(value);
        if (value.Any(char.IsControl))
            throw new ArgumentException("Audio bank names cannot contain control characters.", nameof(value));
        byte[] utf8 = RuntimeReferenceGuards.StrictUtf8.GetBytes(value);
        if (utf8.Length > 256)
            throw new ArgumentException("Audio bank names are limited to 256 UTF-8 bytes.", nameof(value));
        return utf8;
    }
}
