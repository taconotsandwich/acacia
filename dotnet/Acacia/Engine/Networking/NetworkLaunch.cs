using System.Diagnostics.CodeAnalysis;
using System.Formats.Asn1;
using System.Security;
using System.Security.Cryptography;
using System.Text;

namespace Acacia.Engine.Networking;

/// <summary>The launch values that configure a session, and the one a session publishes.</summary>
/// <remarks>
/// An error names the launch key and the form it takes, never the value or the exception that refused it: a launch
/// value can be a secret, and the message of that exception can repeat it.
/// </remarks>
internal static class NetworkLaunch
{
    private const string ListenKey = "net.listen";
    private const string ListenForm =
        "1 to 8 endpoints separated by commas, each `quic://<ip>:<port>` or `ws://<ip>:<port>[/path]`, such as "
        + "`quic://127.0.0.1:0`";
    private const string QuicIdentityKey = "net.quic.identity";
    private const string QuicIdentityForm = "`dev` or `<certificate file>,<key file>` in PEM";
    private const string WebSocketOriginsKey = "net.ws.origins";
    private const string WebSocketOriginsForm =
        "at most 64 `http://` or `https://` origins separated by commas, such as `https://game.example`";
    private const string ConnectKey = "net.connect";
    private const string ConnectForm =
        "one `quic://<host>:<port>`, `ws://<host>:<port>[/path]` or `wss://<host>:<port>[/path]` endpoint with a port "
        + "other than 0, such as `quic://127.0.0.1:7777`";
    private const string QuicTrustKey = "net.quic.trust";
    private const string QuicTrustForm =
        "`webpki` or `pin:<certificate>`, the server's DER certificate in base64url without padding";
    private const string QuicPinKey = "net.quic.pin";

    private const int MaxOrigins = 64;
    private const int MaxOriginBytes = 2048;
    private const int MaxListenerPathBytes = 2048;
    private const int MaxDnsLabelLength = 63;

    /// <summary>
    /// Publish the certificate that <c>net.quic.identity=dev</c> generated, in the form <c>net.quic.trust</c> takes
    /// after <c>pin:</c>. The server it belongs to already runs, so a refusal is logged and stops nothing.
    /// </summary>
    internal static void PublishPin(byte[] certificateDer)
    {
        try
        {
            LaunchValues.Publish(QuicPinKey, Base64Url.Encode(certificateDer));
        }
        catch (Exception error) when (error is InvalidOperationException or ArgumentException)
        {
            Console.Error.WriteLine($"[Acacia.Net] Failed to publish {QuicPinKey}: {error.Message}");
        }
    }

    internal static NetworkClientOptions ClientOptions(NetworkCredentials credentials)
    {
        if (!NetworkEndpoint.TryRead(Required(ConnectKey, ConnectForm), out NetworkEndpoint endpoint))
            throw Needs(ConnectKey, ConnectForm);
        bool isWebSocket = endpoint.Transport == NetworkTransportKind.WebSocket;
        bool canConnect = isWebSocket
            ? Uri.TryCreate(endpoint.ToString(), UriKind.Absolute, out _)
            : IsServerName(endpoint.Host);
        if (endpoint.Port == 0 || !canConnect)
            throw Needs(ConnectKey, ConnectForm);
        return isWebSocket
            ? NetworkClientOptions.WebSocket(endpoint, credentials)
            : NetworkClientOptions.Quic(endpoint, QuicTrust(endpoint.Host), credentials);
    }

    private static QuicClientTrust QuicTrust(string serverName)
    {
        const string PinPrefix = "pin:";
        if (!LaunchValues.TryGet(QuicTrustKey, out string text) || text == "webpki")
            return QuicClientTrust.WebPki(serverName);
        if (!text.StartsWith(PinPrefix, StringComparison.Ordinal))
            throw Needs(QuicTrustKey, QuicTrustForm);
        byte[] certificate;
        try
        {
            certificate = Base64Url.Decode(text[PinPrefix.Length..], NetworkServerIdentity.MaxCertificateBytes);
        }
        catch (FormatException)
        {
            throw Needs(QuicTrustKey, QuicTrustForm);
        }
        return IsCertificate(certificate)
            ? QuicClientTrust.PinnedCertificate(serverName, certificate)
            : throw Needs(QuicTrustKey, QuicTrustForm);
    }

    /// <summary>
    /// Whether a certificate can be valid for <paramref name="host"/>: an address, or a DNS name in ASCII whose last
    /// label is not a number, which would make it look like an address.
    /// </summary>
    internal static bool IsServerName(string host)
    {
        if (NetworkEndpoint.TryReadAddress(host, out _))
            return true;
        string[] labels = (host.EndsWith('.') ? host[..^1] : host).Split('.');
        string last = labels[^1];
        bool isNumber =
            last.All(char.IsAsciiDigit)
            || last.StartsWith("0x", StringComparison.OrdinalIgnoreCase) && last.Skip(2).All(char.IsAsciiHexDigit);
        return host.Length <= QuicClientTrust.MaxServerNameBytes && !isNumber && labels.All(IsDnsLabel);
    }

    private static bool IsDnsLabel(string label) =>
        label.Length is >= 1 and <= MaxDnsLabelLength
        && !label.StartsWith('-')
        && !label.EndsWith('-')
        && label.All(character => char.IsAsciiLetterOrDigit(character) || character is '-' or '_');

    /// <summary>
    /// Whether the bytes have the outer shape of an X.509 certificate: what the issuer signed, the algorithm, and the
    /// signature. The TLS handshake judges the rest.
    /// </summary>
    internal static bool IsCertificate(byte[] der)
    {
        try
        {
            var file = new AsnReader(der, AsnEncodingRules.DER);
            AsnReader certificate = file.ReadSequence();
            file.ThrowIfNotEmpty();
            certificate.ReadSequence();
            certificate.ReadSequence();
            certificate.ReadBitString(out _);
            certificate.ThrowIfNotEmpty();
            return true;
        }
        catch (AsnContentException)
        {
            return false;
        }
    }

    private static string Required(string key, string form) =>
        LaunchValues.TryGet(key, out string value)
            ? value
            : throw NetException.Transport($"launch key `{key}` is not set: it needs {form}");

    private static NetException Needs(string key, string form) =>
        NetException.Transport($"launch key `{key}` needs {form}");

#if !ACACIA_BROWSER
    internal static NetworkServerOptions ServerOptions(JoinTicketAuthenticator authenticator)
    {
        NetworkEndpoint[] endpoints = ListenEndpoints(Required(ListenKey, ListenForm));
        string[] origins = [];
        if (
            endpoints.Any(endpoint => endpoint.Transport == NetworkTransportKind.WebSocket)
            && LaunchValues.TryGet(WebSocketOriginsKey, out string originsText)
        )
            origins = Origins(originsText);
        NetworkServerIdentity? identity = null;
        byte[]? developmentCertificate = null;
        if (
            endpoints.Any(endpoint => endpoint.Transport == NetworkTransportKind.Quic)
            && LaunchValues.TryGet(QuicIdentityKey, out string identityText)
        )
            (identity, developmentCertificate) = ServerIdentity(identityText);

        NetworkListener[] listeners = endpoints
            .Select(endpoint =>
                endpoint.Transport == NetworkTransportKind.Quic
                    ? NetworkListener.QuicWithOptionalIdentity(endpoint.Host, endpoint.Port, identity)
                    : NetworkListener.WebSocket(
                        endpoint.Host,
                        endpoint.Port,
                        endpoint.Path,
                        WebSocketServerSecurity.LocalDevelopment(),
                        origins
                    )
            )
            .ToArray();
        return new NetworkServerOptions(listeners, authenticator, developmentCertificate);
    }

    /// <summary>
    /// The endpoints of <c>net.listen</c>. Each host is an IP address, because a listener binds an address and not a
    /// name.
    /// </summary>
    private static NetworkEndpoint[] ListenEndpoints(string text)
    {
        string[] texts = text.Split(',');
        if (texts.Length > NetworkServerOptions.MaxListeners)
            throw Needs(ListenKey, ListenForm);
        var endpoints = new NetworkEndpoint[texts.Length];
        for (int index = 0; index < texts.Length; index++)
        {
            if (!NetworkEndpoint.TryRead(texts[index], out NetworkEndpoint endpoint))
                throw Needs(ListenKey, ListenForm);
            if (endpoint is { Transport: NetworkTransportKind.WebSocket, Secure: true })
            {
                throw NetException.Transport(
                    $"launch key `{ListenKey}` takes no `wss://` endpoint: listen on `ws://` and set the security in "
                        + "code with `NetworkServerOptions.WithWebSocketSecurity`"
                );
            }
            if (
                !NetworkEndpoint.TryReadAddress(endpoint.Host, out _)
                || Encoding.UTF8.GetByteCount(endpoint.Path) > MaxListenerPathBytes
            )
                throw Needs(ListenKey, ListenForm);
            endpoints[index] = endpoint;
        }
        return endpoints;
    }

    private static string[] Origins(string text)
    {
        string[] origins = text.Split(',', StringSplitOptions.TrimEntries);
        return origins.Length <= MaxOrigins && origins.All(IsOrigin)
            ? origins
            : throw Needs(WebSocketOriginsKey, WebSocketOriginsForm);
    }

    /// <summary>Whether a WebSocket listener takes the origin.</summary>
    internal static bool IsOrigin(string origin) =>
        (
            origin.StartsWith("http://", StringComparison.Ordinal)
            || origin.StartsWith("https://", StringComparison.Ordinal)
        )
        && !origin.AsSpan().ContainsAny('\r', '\n')
        && Encoding.UTF8.GetByteCount(origin) <= MaxOriginBytes;

    /// <summary>The identity of <c>net.quic.identity</c>, and its certificate when it was generated.</summary>
    private static (NetworkServerIdentity Identity, byte[]? DevelopmentCertificate) ServerIdentity(string text)
    {
        if (text.Trim() == "dev")
        {
            // Disposing the generated pair would dispose the identity the listeners keep.
            NetworkServerIdentity generated = QuicLocalDevelopmentIdentity.Generate().ServerIdentity;
            return (generated, generated.CertificateChainDer[0].ToArray());
        }
        string[] files = text.Split(',', StringSplitOptions.TrimEntries);
        return files.Length == 2
            ? (IdentityFromFiles(files[0], files[1]), null)
            : throw Needs(QuicIdentityKey, QuicIdentityForm);
    }

    private static NetworkServerIdentity IdentityFromFiles(string certificatePath, string keyPath)
    {
        var certificates = new List<byte[]>();
        ReadOnlySpan<byte> certificatePem = ReadIdentityFile("certificate", certificatePath);
        while (TryReadPem(ref certificatePem, ["CERTIFICATE"], out byte[]? certificate))
            certificates.Add(certificate);
        if (certificates.Count == 0 || HoldsPemStart(certificatePem) || !certificates.TrueForAll(IsCertificate))
            throw IdentityError("the certificate file holds no PEM certificate chain");

        byte[] keyFile = ReadIdentityFile("key", keyPath);
        byte[]? key = null;
        try
        {
            ReadOnlySpan<byte> keyPem = keyFile;
            if (!TryReadPem(ref keyPem, ["PRIVATE KEY", "RSA PRIVATE KEY", "EC PRIVATE KEY"], out key))
                throw IdentityError("the key file holds no PEM private key");
            return NetworkServerIdentity.FromDer(certificates, key);
        }
        catch (ArgumentException)
        {
            throw IdentityError(
                "an identity is 1 to 16 certificates of at most 1 MiB each and a private key of at most 64 KiB"
            );
        }
        finally
        {
            CryptographicOperations.ZeroMemory(keyFile);
            CryptographicOperations.ZeroMemory(key);
        }
    }

    private static byte[] ReadIdentityFile(string role, string path)
    {
        try
        {
            return File.ReadAllBytes(path);
        }
        catch (Exception error)
            when (error
                    is IOException
                        or UnauthorizedAccessException
                        or SecurityException
                        or ArgumentException
                        or NotSupportedException
            )
        {
            string problem = error switch
            {
                FileNotFoundException or DirectoryNotFoundException => "it does not exist",
                UnauthorizedAccessException or SecurityException => "access to it is denied",
                ArgumentException or NotSupportedException => "its path is not valid",
                _ => "reading it failed",
            };
            throw IdentityError($"the {role} file cannot be read: {problem}");
        }
    }

    private static NetException IdentityError(string problem) =>
        NetException.Transport($"launch key `{QuicIdentityKey}`: {problem}");

    /// <summary>
    /// Read the next block with one of <paramref name="labels"/> and move <paramref name="pem"/> behind it. A block
    /// that is not PEM ends the read, and <paramref name="pem"/> still holds it.
    /// </summary>
    private static bool TryReadPem(
        ref ReadOnlySpan<byte> pem,
        scoped ReadOnlySpan<string> labels,
        [NotNullWhen(true)] out byte[]? der
    )
    {
        while (PemEncoding.TryFindUtf8(pem, out PemFields fields) && !HoldsPemStart(pem[..fields.Location.Start]))
        {
            string label = Encoding.ASCII.GetString(pem[fields.Label]);
            ReadOnlySpan<byte> contents = pem[fields.Base64Data];
            pem = pem[fields.Location.End..];
            if (!labels.Contains(label))
                continue;
            der = new byte[fields.DecodedDataLength];
            System.Buffers.Text.Base64.DecodeFromUtf8(contents, der, out _, out _);
            return true;
        }
        der = null;
        return false;
    }

    private static bool HoldsPemStart(ReadOnlySpan<byte> text) => text.IndexOf("-----BEGIN "u8) >= 0;
#endif
}
