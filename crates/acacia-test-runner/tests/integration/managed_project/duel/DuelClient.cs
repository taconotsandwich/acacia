using System.Globalization;
using Acacia.Engine;
using Acacia.Engine.Networking;

namespace Duel;

/// <summary>
/// Joins the server with the number in the launch value <c>duel.join</c>, and publishes the welcome it gets as
/// <c>duel.welcome</c>: the number and how many the server has welcomed. A game without the launch value joins
/// nothing.
/// </summary>
public sealed partial class DuelClient : AcaciaScript, IStart, IOnDestroy
{
#if ACACIA_SERVER
    public void Start() { }

    public void OnDestroy() { }
#else
    private JoinTicketSigningKey? key;
    private JoinTicketIssuer? issuer;
    private IssuedJoinTicket? ticket;
    private NetworkCredentials? credentials;
    private IDisposable? welcomes;
    private uint number;

    public void Start()
    {
        if (!LaunchValues.TryGet("duel.join", out string join))
            return;
        number = uint.Parse(join, CultureInfo.InvariantCulture);
        key = DuelTickets.Key();
        issuer = JoinTicketIssuer.Create(key, DuelTickets.Audience);
        ticket = issuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(60));
        credentials = ticket.CreateCredentials();
        welcomes = Network.OnMessage<DuelWelcome>(Welcomed);
        Network.ClientConnected += Join;
        Network.StartClient(NetworkClientOptions.FromLaunch(credentials));
    }

    private void Join(ConnectionId server) => Network.Send(new DuelJoin { Number = number }, SendTarget.Server);

    private static void Welcomed(ConnectionId server, DuelWelcome welcome) =>
        LaunchValues.Publish(
            "duel.welcome",
            string.Create(CultureInfo.InvariantCulture, $"{welcome.Number}:{welcome.Clients}")
        );

    public void OnDestroy()
    {
        if (credentials is null)
            return;
        Network.ClientConnected -= Join;
        Network.Stop();
        welcomes?.Dispose();
        credentials.Dispose();
        ticket?.Dispose();
        issuer?.Dispose();
        key?.Dispose();
    }
#endif
}
