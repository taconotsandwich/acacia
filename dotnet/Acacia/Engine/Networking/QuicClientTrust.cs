using System.Text;

namespace Acacia.Engine.Networking;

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
