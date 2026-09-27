using Acacia.Engine.Serialization;

namespace Acacia.Engine;

public enum AudioWaveform : byte
{
    Sine,
    Square,
    Sawtooth,
    Triangle,
    Noise,
}

public sealed partial class AudioClipAsset
{
    public static unsafe AssetHandle<AudioClipAsset> Generated(
        AudioWaveform waveform, double hz, double seconds, int sampleRate = 48_000)
    {
        EnumGuards.ThrowIfUndefined(waveform, nameof(waveform));
        AudioGuards.RequireNonNegative(hz, nameof(hz));
        AudioGuards.RequireNonNegative(seconds, nameof(seconds));
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(sampleRate);

        byte* idBytes = stackalloc byte[16];
        ulong handle;
        AudioInterop.Check(NativeMethods.acacia_audio_clip_generated(
            (byte)waveform, hz, seconds, (uint)sampleRate, (IntPtr)idBytes, (IntPtr)(&handle)),
            "Audio clip generation failed");
        return FromNative(idBytes, handle);
    }

    internal static unsafe AssetHandle<AudioClipAsset> FromNative(byte* idBytes, ulong handle)
    {
        try
        {
            var id = AssetId.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16)));
            return new AssetHandle<AudioClipAsset>(AssetRef<AudioClipAsset>.From(id), handle,
                new AudioClipAsset(id, handle));
        }
        catch
        {
            NativeMethods.acacia_handle_release(handle);
            throw;
        }
    }
}
