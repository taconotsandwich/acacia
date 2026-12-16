#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Security.Cryptography;

namespace Acacia.Engine.Networking;

public sealed class JoinTicketSigningKey : IDisposable
{
    public const int SecretSize = 32;

    private readonly object _gate = new();
    private byte[]? _secret;

    private JoinTicketSigningKey(uint keyId, byte[] secret)
    {
        KeyId = keyId;
        _secret = secret;
    }

    public uint KeyId { get; }

    public static JoinTicketSigningKey FromBytes(uint keyId, ReadOnlySpan<byte> secret)
    {
        if (secret.Length != SecretSize)
            throw new ArgumentException(
                $"Join-ticket signing keys must be exactly {SecretSize} bytes.",
                nameof(secret)
            );
        return new JoinTicketSigningKey(keyId, secret.ToArray());
    }

    internal JoinTicketKeySnapshot CreateSnapshot()
    {
        lock (_gate)
        {
            byte[] secret = _secret ?? throw new ObjectDisposedException(nameof(JoinTicketSigningKey));
            return new JoinTicketKeySnapshot(KeyId, secret.ToArray());
        }
    }

    public void Dispose()
    {
        DisposeCore();
        GC.SuppressFinalize(this);
    }

    ~JoinTicketSigningKey()
    {
        DisposeCore();
    }

    private void DisposeCore()
    {
        lock (_gate)
        {
            if (_secret is null)
                return;
            CryptographicOperations.ZeroMemory(_secret);
            _secret = null;
        }
    }

    public override string ToString() => $"JoinTicketSigningKey(KeyId={KeyId}, redacted)";
}
#endif
