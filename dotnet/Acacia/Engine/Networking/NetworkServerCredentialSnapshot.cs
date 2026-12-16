using System.Security.Cryptography;

namespace Acacia.Engine.Networking;

internal sealed class NetworkServerCredentialSnapshot : IDisposable
{
    private readonly byte[][] _certificateChainDer;
    private readonly byte[] _privateKeyDer;
    private bool _disposed;

    internal NetworkServerCredentialSnapshot(byte[][] certificateChainDer, byte[] privateKeyDer)
    {
        _certificateChainDer = certificateChainDer;
        _privateKeyDer = privateKeyDer;
    }

    internal IReadOnlyList<byte[]> Certificates
    {
        get
        {
            ThrowIfDisposed();
            return _certificateChainDer;
        }
    }
    internal byte[] PrivateKey
    {
        get
        {
            ThrowIfDisposed();
            return _privateKeyDer;
        }
    }

    internal int CertificateCount
    {
        get
        {
            ThrowIfDisposed();
            return _certificateChainDer.Length;
        }
    }

    internal int PrivateKeyLength
    {
        get
        {
            ThrowIfDisposed();
            return _privateKeyDer.Length;
        }
    }

    internal bool PrivateKeyEquals(ReadOnlySpan<byte> expected)
    {
        ThrowIfDisposed();
        return expected.Length == _privateKeyDer.Length
            && CryptographicOperations.FixedTimeEquals(expected, _privateKeyDer);
    }

    public void Dispose()
    {
        Dispose(disposing: true);
        GC.SuppressFinalize(this);
    }

    ~NetworkServerCredentialSnapshot()
    {
        Dispose(disposing: false);
    }

    private void Dispose(bool disposing)
    {
        _ = disposing;
        if (_disposed)
            return;
        CryptographicOperations.ZeroMemory(_privateKeyDer);
        _disposed = true;
    }

    private void ThrowIfDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(NetworkServerCredentialSnapshot));
    }
}
