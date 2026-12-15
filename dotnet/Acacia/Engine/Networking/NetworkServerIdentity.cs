using System.Collections.ObjectModel;
using System.Security.Cryptography;

namespace Acacia.Engine.Networking;

public sealed class NetworkServerIdentity : IDisposable
{
    internal const int MaxCertificateCount = 16;
    internal const int MaxCertificateBytes = 1024 * 1024;
    internal const int MaxPrivateKeyBytes = 64 * 1024;

    private readonly byte[][] _certificateChainDer;
    private readonly byte[] _privateKeyDer;
    private readonly IReadOnlyList<ReadOnlyMemory<byte>> _publicCertificateChain;
    private readonly object _lifetimeLock = new();
    private bool _disposed;

    private NetworkServerIdentity(byte[][] certificateChainDer, byte[] privateKeyDer)
    {
        _certificateChainDer = certificateChainDer;
        _privateKeyDer = privateKeyDer;
        var publicChain = new ReadOnlyMemory<byte>[certificateChainDer.Length];
        for (int i = 0; i < certificateChainDer.Length; i++)
            publicChain[i] = certificateChainDer[i];
        _publicCertificateChain = new ReadOnlyCollection<ReadOnlyMemory<byte>>(publicChain);
    }

    public IReadOnlyList<ReadOnlyMemory<byte>> CertificateChainDer
    {
        get
        {
            lock (_lifetimeLock)
            {
                ThrowIfDisposed();
                return _publicCertificateChain;
            }
        }
    }

    internal NetworkServerCredentialSnapshot CreateCredentialSnapshot()
    {
        lock (_lifetimeLock)
        {
            ThrowIfDisposed();
            byte[]? privateKey = null;
            try
            {
                privateKey = _privateKeyDer.ToArray();
                var certificateChain = new byte[_certificateChainDer.Length][];
                for (int i = 0; i < certificateChain.Length; i++)
                    certificateChain[i] = _certificateChainDer[i].ToArray();
                return new NetworkServerCredentialSnapshot(certificateChain, privateKey);
            }
            catch
            {
                if (privateKey != null)
                    CryptographicOperations.ZeroMemory(privateKey);
                throw;
            }
        }
    }

    public static NetworkServerIdentity FromDer(
        IReadOnlyList<byte[]> certificateChainDer,
        ReadOnlySpan<byte> privateKeyDer
    )
    {
        ArgumentNullException.ThrowIfNull(certificateChainDer);
        if (certificateChainDer.Count is < 1 or > MaxCertificateCount)
            throw new ArgumentOutOfRangeException(nameof(certificateChainDer));
        if (privateKeyDer.IsEmpty || privateKeyDer.Length > MaxPrivateKeyBytes)
            throw new ArgumentOutOfRangeException(nameof(privateKeyDer));

        var copiedChain = new byte[certificateChainDer.Count][];
        for (int i = 0; i < certificateChainDer.Count; i++)
        {
            byte[] certificate = certificateChainDer[i]
                ?? throw new ArgumentException("Certificate chain contains null.", nameof(certificateChainDer));
            if (certificate.Length is < 1 or > MaxCertificateBytes)
                throw new ArgumentOutOfRangeException(nameof(certificateChainDer));
            copiedChain[i] = certificate.ToArray();
        }
        return new NetworkServerIdentity(copiedChain, privateKeyDer.ToArray());
    }

    public byte[][] ExportCertificateChainDer()
    {
        lock (_lifetimeLock)
        {
            ThrowIfDisposed();
            var copy = new byte[_certificateChainDer.Length][];
            for (int i = 0; i < copy.Length; i++)
                copy[i] = _certificateChainDer[i].ToArray();
            return copy;
        }
    }

    public byte[] ExportPrivateKeyDer()
    {
        lock (_lifetimeLock)
        {
            ThrowIfDisposed();
            return _privateKeyDer.ToArray();
        }
    }

    public void Dispose()
    {
        Dispose(disposing: true);
        GC.SuppressFinalize(this);
    }

    ~NetworkServerIdentity()
    {
        Dispose(disposing: false);
    }

    private void Dispose(bool disposing)
    {
        _ = disposing;
        lock (_lifetimeLock)
        {
            if (_disposed)
                return;
            CryptographicOperations.ZeroMemory(_privateKeyDer);
            _disposed = true;
        }
    }

    private void ThrowIfDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(NetworkServerIdentity));
    }
}
