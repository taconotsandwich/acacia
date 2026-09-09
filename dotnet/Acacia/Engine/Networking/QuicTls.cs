using System.Collections.ObjectModel;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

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
        ReadOnlySpan<byte> privateKeyDer)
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

    internal IReadOnlyList<byte[]> Certificates { get { ThrowIfDisposed(); return _certificateChainDer; } }
    internal byte[] PrivateKey { get { ThrowIfDisposed(); return _privateKeyDer; } }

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

    internal unsafe uint StartAuthority(
        ReadOnlySpan<byte> address,
        bool hostMode,
        IntPtr validator,
        IntPtr validatorContext,
        ulong* outValidatorLease)
    {
        ThrowIfDisposed();
        if (validator == IntPtr.Zero)
            throw new ArgumentException("Join-ticket validator must not be null.", nameof(validator));
        if (validatorContext == IntPtr.Zero)
            throw new ArgumentException("Join-ticket validator context must not be null.", nameof(validatorContext));
        if (outValidatorLease == null)
            throw new ArgumentNullException(nameof(outValidatorLease));
        var handles = new RuntimeGCHandle[_certificateChainDer.Length + 1];
        var slices = new FfiByteSlice[_certificateChainDer.Length];
        try
        {
            for (int i = 0; i < _certificateChainDer.Length; i++)
            {
                handles[i] = RuntimeGCHandle.Alloc(_certificateChainDer[i], GCHandleType.Pinned);
                slices[i] = new FfiByteSlice
                {
                    Ptr = handles[i].AddrOfPinnedObject(),
                    Len = _certificateChainDer[i].Length,
                };
            }
            handles[^1] = RuntimeGCHandle.Alloc(_privateKeyDer, GCHandleType.Pinned);
            fixed (byte* addressPtr = address)
            fixed (FfiByteSlice* certificatesPtr = slices)
            {
                return hostMode
                    ? NativeMethods.acacia_net_quic_host_authenticated_v1(
                        (IntPtr)addressPtr,
                        address.Length,
                        (IntPtr)certificatesPtr,
                        slices.Length,
                        handles[^1].AddrOfPinnedObject(),
                        _privateKeyDer.Length,
                        validator,
                        validatorContext,
                        (IntPtr)outValidatorLease)
                    : NativeMethods.acacia_net_quic_listen_authenticated_v1(
                        (IntPtr)addressPtr,
                        address.Length,
                        (IntPtr)certificatesPtr,
                        slices.Length,
                        handles[^1].AddrOfPinnedObject(),
                        _privateKeyDer.Length,
                        validator,
                        validatorContext,
                        (IntPtr)outValidatorLease);
            }
        }
        finally
        {
            foreach (RuntimeGCHandle handle in handles)
            {
                if (handle.IsAllocated)
                    handle.Free();
            }
        }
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

internal enum QuicTrustKind : byte
{
    WebPki,
    CustomRoots,
    PinnedCertificate,
}

public sealed class QuicClientTrust
{
    internal const int MaxServerNameBytes = 253;

    private QuicClientTrust(QuicTrustKind kind, string serverName, byte[][] certificates)
    {
        Kind = kind;
        ServerName = ValidateServerName(serverName);
        Certificates = certificates;
    }

    public string ServerName { get; }
    internal QuicTrustKind Kind { get; }
    internal IReadOnlyList<byte[]> Certificates { get; }

    public static QuicClientTrust WebPki(string serverName) =>
        new(QuicTrustKind.WebPki, serverName, Array.Empty<byte[]>());

    public static QuicClientTrust CustomRoots(string serverName, params byte[][] rootsDer) =>
        new(QuicTrustKind.CustomRoots, serverName, CopyCertificates(rootsDer, nameof(rootsDer)));

    public static QuicClientTrust PinnedCertificate(
        string serverName,
        ReadOnlySpan<byte> certificateDer)
    {
        if (certificateDer.IsEmpty || certificateDer.Length > NetworkServerIdentity.MaxCertificateBytes)
            throw new ArgumentOutOfRangeException(nameof(certificateDer));
        return new QuicClientTrust(
            QuicTrustKind.PinnedCertificate,
            serverName,
            new[] { certificateDer.ToArray() });
    }

    private static byte[][] CopyCertificates(IReadOnlyList<byte[]> certificates, string parameterName)
    {
        ArgumentNullException.ThrowIfNull(certificates);
        if (certificates.Count is < 1 or > NetworkServerIdentity.MaxCertificateCount)
            throw new ArgumentOutOfRangeException(parameterName);
        var copied = new byte[certificates.Count][];
        for (int i = 0; i < certificates.Count; i++)
        {
            byte[] certificate = certificates[i]
                ?? throw new ArgumentException("Certificate collection contains null.", parameterName);
            if (certificate.Length is < 1 or > NetworkServerIdentity.MaxCertificateBytes)
                throw new ArgumentOutOfRangeException(parameterName);
            copied[i] = certificate.ToArray();
        }
        return copied;
    }

    private static string ValidateServerName(string serverName)
    {
        if (string.IsNullOrWhiteSpace(serverName))
            throw new ArgumentException("TLS server name must not be empty.", nameof(serverName));
        string trimmed = serverName.Trim();
        if (Encoding.UTF8.GetByteCount(trimmed) > MaxServerNameBytes)
            throw new ArgumentOutOfRangeException(nameof(serverName));
        return trimmed;
    }
}

public sealed class QuicLocalDevelopmentIdentity : IDisposable
{
    private readonly NetworkServerIdentity _serverIdentity;
    private readonly QuicClientTrust _clientTrust;
    private bool _disposed;

    private QuicLocalDevelopmentIdentity(
        NetworkServerIdentity serverIdentity,
        QuicClientTrust clientTrust)
    {
        _serverIdentity = serverIdentity;
        _clientTrust = clientTrust;
    }

    public NetworkServerIdentity ServerIdentity
    {
        get
        {
            ThrowIfDisposed();
            return _serverIdentity;
        }
    }

    public QuicClientTrust ClientTrust
    {
        get
        {
            ThrowIfDisposed();
            return _clientTrust;
        }
    }

    public static QuicLocalDevelopmentIdentity Generate(string serverName = "localhost")
    {
#if ACACIA_BROWSER
        throw new PlatformNotSupportedException(
            "Browser builds do not support QUIC identities.");
#else
        byte[] name = Encoding.UTF8.GetBytes(serverName);
        if (name.Length is < 1 or > QuicClientTrust.MaxServerNameBytes)
            throw new ArgumentOutOfRangeException(nameof(serverName));

        byte[] certificate = new byte[4096];
        byte[] privateKey = new byte[4096];
        try
        {
            for (int attempt = 0; attempt < 3; attempt++)
            {
                int certificateLength = 0;
                int privateKeyLength = 0;
                uint status;
                unsafe
                {
                    fixed (byte* namePtr = name)
                    fixed (byte* certificatePtr = certificate)
                    fixed (byte* privateKeyPtr = privateKey)
                    {
                        status = NativeMethods.acacia_net_quic_generate_local_development_identity(
                            (IntPtr)namePtr,
                            name.Length,
                            (IntPtr)certificatePtr,
                            certificate.Length,
                            (IntPtr)(&certificateLength),
                            (IntPtr)privateKeyPtr,
                            privateKey.Length,
                            (IntPtr)(&privateKeyLength));
                    }
                }

                if (status == 0)
                {
                    byte[] certificateDer = certificate.AsSpan(0, certificateLength).ToArray();
                    NetworkServerIdentity identity = NetworkServerIdentity.FromDer(
                        new[] { certificateDer },
                        privateKey.AsSpan(0, privateKeyLength));
                    try
                    {
                        return new QuicLocalDevelopmentIdentity(
                            identity,
                            QuicClientTrust.PinnedCertificate(serverName, certificateDer));
                    }
                    catch
                    {
                        identity.Dispose();
                        throw;
                    }
                }

                if (certificateLength <= certificate.Length && privateKeyLength <= privateKey.Length)
                    NetStatus.ThrowIfError(status, "acacia_net_quic_generate_local_development_identity");
                if (certificateLength is < 1 or > NetworkServerIdentity.MaxCertificateBytes
                    || privateKeyLength is < 1 or > NetworkServerIdentity.MaxPrivateKeyBytes)
                    NetStatus.ThrowIfError(status, "acacia_net_quic_generate_local_development_identity");

                NetStatus.ConsumeAndIgnoreLastError();
                certificate = new byte[Math.Min(
                    NetworkServerIdentity.MaxCertificateBytes,
                    Math.Max(certificateLength + 1024, certificate.Length * 2))];
                CryptographicOperations.ZeroMemory(privateKey);
                privateKey = new byte[Math.Min(
                    NetworkServerIdentity.MaxPrivateKeyBytes,
                    Math.Max(privateKeyLength + 1024, privateKey.Length * 2))];
            }

            throw new InvalidOperationException("Local QUIC identity output did not stabilize.");
        }
        finally
        {
            CryptographicOperations.ZeroMemory(privateKey);
        }
#endif
    }

    public void Dispose()
    {
        if (_disposed)
            return;
        _serverIdentity.Dispose();
        _disposed = true;
        GC.SuppressFinalize(this);
    }

    private void ThrowIfDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(QuicLocalDevelopmentIdentity));
    }
}
