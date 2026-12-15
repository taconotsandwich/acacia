#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Security.Cryptography;

namespace Acacia.Engine.Networking;

internal sealed class JoinTicketKeySnapshot : IDisposable
{
    public JoinTicketKeySnapshot(uint keyId, byte[] secret)
    {
        KeyId = keyId;
        Secret = secret;
    }

    public uint KeyId { get; }
    public byte[] Secret { get; }

    public void Dispose()
    {
        CryptographicOperations.ZeroMemory(Secret);
        GC.SuppressFinalize(this);
    }

    ~JoinTicketKeySnapshot()
    {
        CryptographicOperations.ZeroMemory(Secret);
    }
}
#endif
