namespace Acacia.Engine.Audio;

/// <summary>Owned bank residency. Disposal can reclaim assets and must run
/// outside audio callbacks; it also works after the originating world closes.</summary>
public sealed class AudioBankLease : IDisposable
{
    private readonly ulong _identity;
    private int _disposed;

    internal AudioBankLease(AudioBank bank, ulong identity)
    {
        if (identity == 0)
            throw new ArgumentException("Bank lease identity must not be zero.", nameof(identity));
        Bank = bank;
        _identity = identity;
    }

    public AudioBank Bank { get; }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(
                NativeMethods.acacia_audio_bank_release_lease(_identity),
                "Audio bank lease release failed"
            );
    }
}
