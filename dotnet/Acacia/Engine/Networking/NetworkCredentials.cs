#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Security.Cryptography;

namespace Acacia.Engine.Networking;

public sealed class NetworkCredentials : IDisposable
{
    private readonly object _gate = new();
    private byte[]? _ticket;

    private NetworkCredentials(byte[] ticket)
    {
        _ticket = ticket;
    }

    public static NetworkCredentials JoinTicket(ReadOnlySpan<byte> ticket)
    {
        JoinTicketWire.ValidateTicketSize(ticket.Length, nameof(ticket));
        return new NetworkCredentials(ticket.ToArray());
    }

    public static NetworkCredentials JoinTicket(string base64UrlTicket)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(base64UrlTicket);
        byte[] ticket = Base64Url.Decode(base64UrlTicket, JoinTicketWire.MaxTicketBytes);
        try
        {
            JoinTicketWire.ValidateTicketSize(ticket.Length, nameof(base64UrlTicket));
            return new NetworkCredentials(ticket);
        }
        catch
        {
            CryptographicOperations.ZeroMemory(ticket);
            throw;
        }
    }

    internal byte[] CreateSnapshot()
    {
        lock (_gate)
        {
            byte[] ticket = _ticket
                ?? throw new ObjectDisposedException(nameof(NetworkCredentials));
            return ticket.ToArray();
        }
    }

    public void Dispose()
    {
        DisposeCore();
        GC.SuppressFinalize(this);
    }

    ~NetworkCredentials()
    {
        DisposeCore();
    }

    private void DisposeCore()
    {
        lock (_gate)
        {
            if (_ticket is null)
                return;
            CryptographicOperations.ZeroMemory(_ticket);
            _ticket = null;
        }
    }

    public override string ToString() => "NetworkCredentials(JoinTicket, redacted)";
}
#endif
