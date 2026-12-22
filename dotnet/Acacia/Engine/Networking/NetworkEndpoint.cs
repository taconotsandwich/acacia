// Public managed networking API. Sugar layer over `SessionManager.Default`
// (see NetSession.cs); each call routes through the world-owned session.
//
// Authoritative spec for the C ABI this binds against:
//   crates/acacia-net-ffi/src/lib.rs
//
// NativeAOT compliance: no reflection, no MakeGenericType, no DynamicMethod.
// Generic methods like `Send<T>` are allowed because the C# source generator
// (sibling W4c agent) emits concrete instantiations at user call sites.

using System.Diagnostics.CodeAnalysis;
using System.Globalization;
using System.Net;
using System.Net.Sockets;
using System.Text;

namespace Acacia.Engine.Networking;

/// <summary>Network endpoint with an explicit transport kind.</summary>
/// <remarks>
/// The text form, read by <see cref="Parse"/> and written by <see cref="ToString"/>, is
/// <c>quic://&lt;host&gt;:&lt;port&gt;</c>, <c>ws://&lt;host&gt;:&lt;port&gt;&lt;path&gt;</c> or
/// <c>wss://&lt;host&gt;:&lt;port&gt;&lt;path&gt;</c>, with an IPv6 host in brackets.
/// </remarks>
public readonly record struct NetworkEndpoint
{
    public NetworkEndpoint(
        NetworkTransportKind transport,
        string host,
        ushort port,
        string path = "",
        bool secure = false
    )
    {
        if (transport == NetworkTransportKind.Unspecified)
            throw new ArgumentException("Network endpoint transport must be explicit.", nameof(transport));
        if (transport is not NetworkTransportKind.Quic and not NetworkTransportKind.WebSocket)
        {
            throw new ArgumentOutOfRangeException(
                nameof(transport),
                transport,
                "Network endpoint transport must be QUIC or WebSocket."
            );
        }
        if (string.IsNullOrWhiteSpace(host))
            throw new ArgumentException("Network endpoint host must not be empty.", nameof(host));

        Transport = transport;
        Host = host.Trim();
        Port = port;
        Path = NormalizePath(path);
        Secure = transport == NetworkTransportKind.Quic || secure;
        Address = port == 0 ? Host : FormatHostAndPort(Host, port);
    }

    private NetworkEndpoint(
        NetworkTransportKind transport,
        string host,
        ushort port,
        string path,
        bool secure,
        string address
    )
    {
        Transport = transport;
        Host = host;
        Port = port;
        Path = NormalizePath(path);
        Secure = transport == NetworkTransportKind.Quic || secure;
        Address = address;
    }

    public NetworkTransportKind Transport { get; }
    public string Host { get; }
    public ushort Port { get; }
    public string Path { get; }
    public bool Secure { get; }
    public string Address { get; }

    public static NetworkEndpoint Quic(string address)
    {
        if (string.IsNullOrWhiteSpace(address))
            throw new ArgumentException("QUIC endpoint address must not be empty.", nameof(address));

        string trimmed = address.Trim();
        if (
            !Uri.TryCreate("quic://" + trimmed, UriKind.Absolute, out Uri? uri)
            || string.IsNullOrWhiteSpace(uri.Host)
            || uri.Port is < 1 or > ushort.MaxValue
            || (uri.AbsolutePath.Length > 0 && uri.AbsolutePath != "/")
            || uri.Query.Length != 0
            || uri.Fragment.Length != 0
            || uri.UserInfo.Length != 0
        )
        {
            throw new ArgumentException("QUIC endpoint address must be host:port or [IPv6]:port.", nameof(address));
        }
        return new NetworkEndpoint(
            NetworkTransportKind.Quic,
            host: uri.Host,
            port: (ushort)uri.Port,
            path: "",
            secure: false,
            address: FormatHostAndPort(uri.Host, (ushort)uri.Port)
        );
    }

    public static NetworkEndpoint Quic(string host, ushort port) => new(NetworkTransportKind.Quic, host, port);

    public static NetworkEndpoint WebSocket(string host, ushort port, string path = "/", bool secure = false) =>
        new(NetworkTransportKind.WebSocket, host, port, path, secure);

    public static NetworkEndpoint WebSocket(Uri uri)
    {
        ArgumentNullException.ThrowIfNull(uri);
        if (uri.Scheme != "ws" && uri.Scheme != "wss")
            throw new ArgumentException("WebSocket endpoint URI must use ws:// or wss://.", nameof(uri));
        int port = uri.IsDefaultPort ? (uri.Scheme == "wss" ? 443 : 80) : uri.Port;
        if (port < 0 || port > ushort.MaxValue)
            throw new ArgumentOutOfRangeException(nameof(uri), "WebSocket endpoint port is outside the ushort range.");
        return WebSocket(uri.Host, (ushort)port, uri.AbsolutePath, uri.Scheme == "wss");
    }

    /// <summary>
    /// Read an endpoint from its text form. The scheme is read in any case, and a WebSocket endpoint without a path
    /// has the path <c>/</c>.
    /// </summary>
    /// <exception cref="ArgumentNullException"><paramref name="text"/> is null.</exception>
    /// <exception cref="FormatException">
    /// <paramref name="text"/> is no endpoint. The message does not repeat it, because it can come from a launch value,
    /// and a launch value can be a secret.
    /// </exception>
    public static NetworkEndpoint Parse(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        return TryRead(text, out NetworkEndpoint endpoint)
            ? endpoint
            : throw new FormatException(
                "a network endpoint is `quic://<host>:<port>`, `ws://<host>:<port>[/path]` or "
                    + "`wss://<host>:<port>[/path]`, with an IPv6 host in brackets and no user info, query or fragment"
            );
    }

    /// <summary>The text form, which <see cref="Parse"/> reads.</summary>
    public override string ToString() =>
        Transport switch
        {
            NetworkTransportKind.Quic => $"quic://{FormatHostAndPort(Host, Port)}",
            NetworkTransportKind.WebSocket =>
                $"{(Secure ? "wss" : "ws")}://{FormatHostAndPort(Host, Port)}{(Path.Length == 0 ? "/" : Path)}",
            _ => string.Empty,
        };

    public Uri ToUri()
    {
        return Transport switch
        {
            NetworkTransportKind.WebSocket => new UriBuilder(Secure ? "wss" : "ws", Host, Port, Path).Uri,
            _ => throw new InvalidOperationException($"Network transport {Transport} does not have a URI form."),
        };
    }

    internal static bool TryRead(string text, out NetworkEndpoint endpoint) =>
        TryReadBound(text, out endpoint)
        && !endpoint.Path.Any(character => character is '?' or '#' || char.IsControl(character));

    /// <summary>
    /// Read the text form of what a listener is bound to. The path can hold any character, because the listener has
    /// its own rules for it and has accepted this one.
    /// </summary>
    internal static bool TryReadBound(string text, out NetworkEndpoint endpoint)
    {
        endpoint = default;
        string trimmed = text.Trim();
        int schemeEnd = trimmed.IndexOf("://", StringComparison.Ordinal);
        if (schemeEnd < 0)
            return false;
        string scheme = trimmed[..schemeEnd];
        string rest = trimmed[(schemeEnd + 3)..];
        int pathStart = rest.IndexOf('/');
        string authority = pathStart < 0 ? rest : rest[..pathStart];
        string path = pathStart < 0 ? "/" : rest[pathStart..];
        int hostEnd = authority.LastIndexOf(':');
        if (hostEnd < 0 || !TryReadHost(authority[..hostEnd], out string host))
            return false;
        // `ushort.TryParse` also takes trailing null characters.
        ReadOnlySpan<char> digits = authority.AsSpan(hostEnd + 1);
        if (
            digits.ContainsAnyExceptInRange('0', '9')
            || !ushort.TryParse(digits, NumberStyles.None, CultureInfo.InvariantCulture, out ushort port)
        )
            return false;

        if (Ascii.EqualsIgnoreCase(scheme, "quic") && path == "/")
            endpoint = Quic(host, port);
        else if (Ascii.EqualsIgnoreCase(scheme, "ws"))
            endpoint = WebSocket(host, port, path);
        else if (Ascii.EqualsIgnoreCase(scheme, "wss"))
            endpoint = WebSocket(host, port, path, secure: true);
        else
            return false;
        return true;
    }

    /// <summary>
    /// The host a text form writes: an IPv6 address in brackets, or a name or IPv4 address, neither of which holds a
    /// character that has a meaning in the form.
    /// </summary>
    private static bool TryReadHost(string written, out string host)
    {
        if (written.StartsWith('[') && written.EndsWith(']'))
        {
            host = written[1..^1];
            return TryReadAddress(host, out IPAddress? address)
                && address.AddressFamily == AddressFamily.InterNetworkV6;
        }
        host = written;
        return written.Length != 0
            && written
                .EnumerateRunes()
                .All(rune => Rune.IsLetter(rune) || Rune.IsNumber(rune) || rune.Value is '-' or '.' or '_');
    }

    /// <summary>
    /// Read an address in its usual form. <see cref="IPAddress.TryParse(string, out IPAddress)"/> also takes an IPv4
    /// address with fewer than four parts or in another base, and an IPv6 address with brackets, a port, a prefix
    /// length or a scope.
    /// </summary>
    internal static bool TryReadAddress(string text, [NotNullWhen(true)] out IPAddress? address) =>
        IPAddress.TryParse(text, out address)
        && (
            address.AddressFamily == AddressFamily.InterNetworkV6
                ? !text.AsSpan().ContainsAny("[]%/")
                : address.ToString() == text
        );

    private static string NormalizePath(string path)
    {
        if (string.IsNullOrWhiteSpace(path))
            return "";
        string trimmed = path.Trim();
        return trimmed.StartsWith("/", StringComparison.Ordinal) ? trimmed : "/" + trimmed;
    }

    internal static string FormatHostAndPort(string host, ushort port)
    {
        string trimmed = host.Trim();
        if (trimmed.StartsWith("[", StringComparison.Ordinal) && trimmed.EndsWith("]", StringComparison.Ordinal))
        {
            return $"{trimmed}:{port}";
        }
        return
            IPAddress.TryParse(trimmed, out IPAddress? address) && address.AddressFamily == AddressFamily.InterNetworkV6
            ? $"[{trimmed}]:{port}"
            : $"{trimmed}:{port}";
    }

    internal static bool IsLoopbackHost(string host)
    {
        string normalized = host.Trim().TrimStart('[').TrimEnd(']');
        return string.Equals(normalized, "localhost", StringComparison.OrdinalIgnoreCase)
            || IPAddress.TryParse(normalized, out IPAddress? address) && IPAddress.IsLoopback(address);
    }
}
