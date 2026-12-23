using Acacia.Engine.Networking;
using Acacia.Testing;

namespace Duel;

public sealed class DuelCases
{
    private const int FrameBudget = 6000;
    private const int TimeBudget = 120_000;

    [AcaciaTest(
        Plan = "duel",
        Instance = "client",
        Host = TestHost.Player,
        MaxFrames = FrameBudget,
        TimeoutMilliseconds = TimeBudget
    )]
    public Task JoinsTheServerOfThePlan(TestContext test) => JoinAsFirstClient(test, 41);

    [AcaciaTest(
        Plan = "duel",
        Instance = "client",
        Host = TestHost.Player,
        MaxFrames = FrameBudget,
        TimeoutMilliseconds = TimeBudget
    )]
    public Task JoinsAServerOfItsOwn(TestContext test) => JoinAsFirstClient(test, 42);

    private static async Task JoinAsFirstClient(TestContext test, uint number)
    {
        using JoinTicketSigningKey key = DuelTickets.Key();
        using JoinTicketIssuer issuer = JoinTicketIssuer.Create(key, DuelTickets.Audience);
        using IssuedJoinTicket ticket = issuer.Issue(Guid.NewGuid(), TimeSpan.FromSeconds(60));
        using NetworkCredentials credentials = ticket.CreateCredentials();
        bool connected = false;
        DuelWelcome? welcome = null;
        void Connected(ConnectionId server) => connected = true;
        using IDisposable welcomes = Network.OnMessage<DuelWelcome>((_, message) => welcome = message);
        Network.ClientConnected += Connected;
        try
        {
            Network.StartClient(NetworkClientOptions.FromLaunch(credentials));
            await Until(test, () => connected);
            Network.Send(new DuelJoin { Number = number }, SendTarget.Server);
            await Until(test, () => welcome is not null);
        }
        finally
        {
            Network.ClientConnected -= Connected;
            Network.Stop();
        }
        Expect.Equal(number, welcome!.Value.Number);
        Expect.Equal(1u, welcome.Value.Clients);
    }

    /// <summary>
    /// Runs frames until <paramref name="condition"/> holds. The server lives in real time, and the frames of a test do
    /// not, so each one gives the server a moment.
    /// </summary>
    private static async Task Until(TestContext test, Func<bool> condition)
    {
        while (!condition())
        {
            Thread.Sleep(5);
            await test.Wait.Frames(1);
        }
    }
}
