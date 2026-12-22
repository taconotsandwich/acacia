#if !ACACIA_BROWSER
using System.Security.Cryptography;
using System.Text;
#endif

namespace Acacia.Engine.Networking;

public sealed class QuicLocalDevelopmentIdentity : IDisposable
{
    private readonly NetworkServerIdentity _serverIdentity;
    private readonly QuicClientTrust _clientTrust;
    private bool _disposed;

    private QuicLocalDevelopmentIdentity(NetworkServerIdentity serverIdentity, QuicClientTrust clientTrust)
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

    /// <summary>
    /// Generate a self-signed identity for <paramref name="serverName"/>, with the client trust that pins it. The
    /// certificate for <c>localhost</c> is also valid for <c>127.0.0.1</c> and <c>::1</c>, and the one for any other
    /// name only for that name.
    /// </summary>
    public static QuicLocalDevelopmentIdentity Generate(string serverName = "localhost")
    {
#if ACACIA_BROWSER
        throw new PlatformNotSupportedException("Browser builds do not support QUIC identities.");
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
                            (IntPtr)(&privateKeyLength)
                        );
                    }
                }

                if (status == 0)
                {
                    byte[] certificateDer = certificate.AsSpan(0, certificateLength).ToArray();
                    NetworkServerIdentity identity = NetworkServerIdentity.FromDer(
                        new[] { certificateDer },
                        privateKey.AsSpan(0, privateKeyLength)
                    );
                    try
                    {
                        return new QuicLocalDevelopmentIdentity(
                            identity,
                            QuicClientTrust.PinnedCertificate(serverName, certificateDer)
                        );
                    }
                    catch
                    {
                        identity.Dispose();
                        throw;
                    }
                }

                if (certificateLength <= certificate.Length && privateKeyLength <= privateKey.Length)
                    NetStatus.ThrowIfError(status, "acacia_net_quic_generate_local_development_identity");
                if (
                    certificateLength is < 1 or > NetworkServerIdentity.MaxCertificateBytes
                    || privateKeyLength is < 1 or > NetworkServerIdentity.MaxPrivateKeyBytes
                )
                    NetStatus.ThrowIfError(status, "acacia_net_quic_generate_local_development_identity");

                NetStatus.ConsumeAndIgnoreLastError();
                certificate = new byte[
                    Math.Min(
                        NetworkServerIdentity.MaxCertificateBytes,
                        Math.Max(certificateLength + 1024, certificate.Length * 2)
                    )
                ];
                CryptographicOperations.ZeroMemory(privateKey);
                privateKey = new byte[
                    Math.Min(
                        NetworkServerIdentity.MaxPrivateKeyBytes,
                        Math.Max(privateKeyLength + 1024, privateKey.Length * 2)
                    )
                ];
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
