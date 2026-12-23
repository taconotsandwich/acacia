using Acacia.Engine;
using Acacia.Engine.Networking;

namespace Duel;

/// <summary>Tells each client how many the server has welcomed. In a client's world it serves nobody.</summary>
public sealed partial class DuelServer : AcaciaScript, IStart, IOnDestroy
{
#if ACACIA_SERVER
    private JoinTicketSigningKey? key;
    private JoinTicketAuthenticator? authenticator;
    private IDisposable? joins;
    private uint clients;

    public void Start()
    {
        key = DuelTickets.Key();
        authenticator = JoinTicketAuthenticator.Create(
            key,
            new JoinTicketValidationOptions { Audience = DuelTickets.Audience }
        );
        joins = Network.OnMessage<DuelJoin>(Welcome);
        Network.StartServer(NetworkServerOptions.FromLaunch(authenticator));
    }

    private void Welcome(ConnectionId client, DuelJoin join)
    {
        clients++;
        Console.WriteLine($"welcomed client {clients}");
        Network.Send(new DuelWelcome { Number = join.Number, Clients = clients }, client);
    }

    public void OnDestroy()
    {
        Network.Stop();
        joins?.Dispose();
        authenticator?.Dispose();
        key?.Dispose();
    }
#else
    public void Start() { }

    public void OnDestroy() { }
#endif
}
