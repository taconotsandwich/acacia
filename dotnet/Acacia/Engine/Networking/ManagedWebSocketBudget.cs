using System.Buffers.Binary;
using System.Collections.Generic;
using System.Net;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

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

        string host = UnwrapIpv6Brackets(endpoint.Host);
        if (IPAddress.TryParse(host, out IPAddress? literal))
            return SelectCandidates(endpoint.Port, new[] { literal });

        IPAddress[] resolved;
        try
        {
            resolved = Dns.GetHostAddresses(host);
        }
        catch (SocketException ex)
        {
            throw new NetException(
                $"QUIC endpoint host '{host}' could not be resolved: {ex.Message}",
                NetError.Transport);
        }

        IReadOnlyList<IPEndPoint> candidates = SelectCandidates(endpoint.Port, resolved);
        if (candidates.Count == 0)
        {
            throw new NetException(
                $"QUIC endpoint host '{host}' resolved no IPv4 or IPv6 addresses.",
                NetError.Transport);
        }
        return candidates;
    }

    internal static IPEndPoint ResolveOne(string host, ushort port)
    {
        var endpoint = new NetworkEndpoint(NetworkTransportKind.Quic, host, port);
        return Resolve(endpoint)[0];
    }

    internal static IReadOnlyList<IPEndPoint> SelectCandidates(
        ushort port,
        IEnumerable<IPAddress> addresses)
    {
        var result = new List<IPEndPoint>(MaxCandidates);
        var seen = new HashSet<IPAddress>();
        foreach (IPAddress address in addresses)
        {
            if (address.AddressFamily is not AddressFamily.InterNetwork
                and not AddressFamily.InterNetworkV6)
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
        return trimmed.Length >= 2
            && trimmed[0] == '['
            && trimmed[^1] == ']'
                ? trimmed[1..^1]
                : trimmed;
    }
}

internal sealed class ManagedWebSocketBudget
{
    private readonly object _lock = new();
    private readonly int _maximumOutboundCount;
    private readonly int _maximumOutboundBytes;
    private readonly int _maximumFragmentedReceiveBytes;
    private int _outboundCount;
    private int _outboundBytes;
    private int _fragmentedReceiveBytes;

    internal ManagedWebSocketBudget(
        int maximumOutboundCount,
        int maximumOutboundBytes,
        int maximumFragmentedReceiveBytes)
    {
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(maximumOutboundCount);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(maximumOutboundBytes);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(maximumFragmentedReceiveBytes);
        _maximumOutboundCount = maximumOutboundCount;
        _maximumOutboundBytes = maximumOutboundBytes;
        _maximumFragmentedReceiveBytes = maximumFragmentedReceiveBytes;
    }

    internal bool TryReserveOutbound(int recipientCount, int frameBytes)
    {
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(recipientCount);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(frameBytes);
        lock (_lock)
        {
            if (recipientCount > _maximumOutboundCount - _outboundCount
                || frameBytes > _maximumOutboundBytes - _outboundBytes)
            {
                return false;
            }
            _outboundCount += recipientCount;
            _outboundBytes += frameBytes;
            return true;
        }
    }

    internal void ReleaseOutboundRecipient(int frameBytes, bool releaseFrame)
    {
        lock (_lock)
        {
            if (_outboundCount <= 0)
                throw new InvalidOperationException("WebSocket outbound count accounting underflowed.");
            _outboundCount--;
            if (!releaseFrame)
                return;
            if (frameBytes <= 0 || frameBytes > _outboundBytes)
                throw new InvalidOperationException("WebSocket outbound byte accounting underflowed.");
            _outboundBytes -= frameBytes;
        }
    }

    internal bool TryReserveFragmentedReceive(int bytes)
    {
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(bytes);
        lock (_lock)
        {
            if (bytes > _maximumFragmentedReceiveBytes - _fragmentedReceiveBytes)
                return false;
            _fragmentedReceiveBytes += bytes;
            return true;
        }
    }

    internal void ReleaseFragmentedReceive(int bytes)
    {
        if (bytes == 0)
            return;
        lock (_lock)
        {
            if (bytes < 0 || bytes > _fragmentedReceiveBytes)
                throw new InvalidOperationException("WebSocket receive byte accounting underflowed.");
            _fragmentedReceiveBytes -= bytes;
        }
    }

    internal int OutboundCount
    {
        get
        {
            lock (_lock)
                return _outboundCount;
        }
    }

    internal int OutboundBytes
    {
        get
        {
            lock (_lock)
                return _outboundBytes;
        }
    }

    internal int FragmentedReceiveBytes
    {
        get
        {
            lock (_lock)
                return _fragmentedReceiveBytes;
        }
    }
}
