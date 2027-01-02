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
    public static unsafe long Trim(long targetBytes)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(targetBytes);
        FfiAudioSampleMemory value;
        AudioInterop.Check(
            NativeMethods.acacia_audio_bank_trim((ulong)targetBytes, (IntPtr)(&value)),
            "Audio bank trim failed"
        );
        return AudioSampleMemory.FromNative(value).ResidentBytes;
    }

    internal static byte[] Name(string value) =>
        Name(value, "names require 1..=256 UTF-8 bytes without control characters");

    /// <summary>The name of an entry to look up: no entry holds a name the bank refuses, so Rust misses it.</summary>
    internal static byte[] EntryName(string value) => Name(value, "unknown bank asset");

    private static byte[] Name(string value, string reason)
    {
        ArgumentNullException.ThrowIfNull(value);
        AudioGuards.RequireParameter(value.Length != 0 && !value.Any(char.IsControl), "audio bank", reason);
        byte[] utf8 = RuntimeReferenceGuards.StrictUtf8.GetBytes(value);
        AudioGuards.RequireParameter(utf8.Length <= 256, "audio bank", reason);
        return utf8;
    }
}
