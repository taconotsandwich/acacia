using System.Net;
using System.Net.Sockets;

namespace Acacia.Engine.Networking;

internal static class QuicEndpointResolver
{
    internal const int MaxCandidates = 8;

    public static IReadOnlyList<IPEndPoint> Resolve(NetworkEndpoint endpoint)
    {
        if (endpoint.Transport != NetworkTransportKind.Quic)
            throw new ArgumentException("Endpoint must use QUIC.", nameof(endpoint));
        if (endpoint.Port == 0)
            throw new ArgumentException("QUIC endpoint port must be non-zero.", nameof(endpoint));

        return ResolveHost(endpoint.Host, endpoint.Port);
    }

    /// <summary>The address a listener binds, whose port 0 takes a free port.</summary>
    internal static IPEndPoint ResolveOne(string host, ushort port) => ResolveHost(host, port)[0];

    private static IReadOnlyList<IPEndPoint> ResolveHost(string writtenHost, ushort port)
    {
        string host = UnwrapIpv6Brackets(writtenHost);
        if (IPAddress.TryParse(host, out IPAddress? literal))
            return SelectCandidates(port, new[] { literal });

        IPAddress[] resolved;
        try
        {
            resolved = Dns.GetHostAddresses(host);
        }
        catch (SocketException ex)
        {
            throw new NetException(
                $"QUIC endpoint host '{host}' could not be resolved: {ex.Message}",
                NetError.Transport
            );
        }

        IReadOnlyList<IPEndPoint> candidates = SelectCandidates(port, resolved);
        if (candidates.Count == 0)
        {
            throw new NetException(
                $"QUIC endpoint host '{host}' resolved no IPv4 or IPv6 addresses.",
                NetError.Transport
            );
        }
        return candidates;
    }

    internal static IReadOnlyList<IPEndPoint> SelectCandidates(ushort port, IEnumerable<IPAddress> addresses)
    {
        var result = new List<IPEndPoint>(MaxCandidates);
        var seen = new HashSet<IPAddress>();
        foreach (IPAddress address in addresses)
        {
            if (address.AddressFamily is not AddressFamily.InterNetwork and not AddressFamily.InterNetworkV6)
            {
                continue;
            }
            if (!seen.Add(address))
                continue;
            result.Add(new IPEndPoint(address, port));
            if (result.Count == MaxCandidates)
                break;
        }
        return result;
    }

    private static string UnwrapIpv6Brackets(string host)
    {
        string trimmed = host.Trim();
        return trimmed.Length >= 2 && trimmed[0] == '[' && trimmed[^1] == ']' ? trimmed[1..^1] : trimmed;
    }
}
