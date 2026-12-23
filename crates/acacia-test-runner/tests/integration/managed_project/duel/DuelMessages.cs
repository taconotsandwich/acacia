using Acacia.Engine.Networking;

namespace Duel;

[NetMessage]
public struct DuelJoin : INetMessage
{
    public uint Number;
}

[NetMessage]
public struct DuelWelcome : INetMessage
{
    public uint Number;
    public uint Clients;
}

/// <summary>The key and the audience that the server and its clients agree on.</summary>
internal static class DuelTickets
{
    internal const string Audience = "duel";

    internal static JoinTicketSigningKey Key() =>
        JoinTicketSigningKey.FromBytes(1, Enumerable.Repeat((byte)7, JoinTicketSigningKey.SecretSize).ToArray());
}
