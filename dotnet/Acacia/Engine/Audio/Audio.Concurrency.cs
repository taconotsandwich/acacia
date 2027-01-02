namespace Acacia.Engine.Audio;

public static partial class Audio
{
    public static IDisposable OnConcurrencyDecision(Action<AudioConcurrencyDecision> callback) =>
        AudioEventDispatcher.OnConcurrencyDecision(callback);

    internal static unsafe AudioConcurrencyDiagnostics ConcurrencyDiagnostics
    {
        get
        {
            FfiAudioConcurrencyDiagnostics value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_concurrency_get_diagnostics((IntPtr)(&value)),
                "Concurrency diagnostics read failed"
            );
            return new(value.Rejected, value.Stolen, value.DroppedNotices);
        }
    }

    /// <summary>
    /// Configure a shared voice and event limit. Active groups cannot be changed. At most 64 groups and 4,096 pending
    /// owner cooldowns are supported.
    /// </summary>
    public static unsafe void ConfigureConcurrency(string name, AudioConcurrencySettings settings)
    {
        byte[] bytes = ConcurrencyName(name);
        FfiAudioConcurrencySettings value = settings.ToNative();
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_concurrency_configure((IntPtr)data, bytes.Length, (IntPtr)(&value)),
                "Concurrency configuration failed"
            );
    }

    public static unsafe AudioConcurrencySettings? GetConcurrency(string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        if (bytes.Length > 256)
            throw new ArgumentOutOfRangeException(nameof(name));
        FfiAudioConcurrencySettings value;
        fixed (byte* data = bytes)
        {
            int result = NativeMethods.acacia_audio_concurrency_get((IntPtr)data, bytes.Length, (IntPtr)(&value));
            if (result < 0)
                throw AudioException.Failure("Concurrency read failed");
            return result == 0 ? null : AudioConcurrencySettings.FromNative(value);
        }
    }

    public static unsafe void RemoveConcurrency(string name)
    {
        // No group is configured under a name Rust refuses to configure.
        byte[] bytes = ConcurrencyNameOrNull(name) ?? throw AudioException.InvalidEvent("unknown concurrency group");
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_concurrency_remove((IntPtr)data, bytes.Length),
                "Concurrency removal failed"
            );
    }

    internal static byte[] ConcurrencyName(string name) =>
        ConcurrencyNameOrNull(name)
        ?? throw AudioException.InvalidParameter("concurrency", "concurrency names need 1 to 256 UTF-8 bytes");

    private static byte[]? ConcurrencyNameOrNull(string name)
    {
        ArgumentNullException.ThrowIfNull(name);
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        return !string.IsNullOrWhiteSpace(name) && bytes.Length <= 256 ? bytes : null;
    }
}
