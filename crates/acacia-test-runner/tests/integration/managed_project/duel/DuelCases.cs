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

    /// <summary>
    /// Starts a server and two clients of the game, each a process of its own, and lets the second client leave and
    /// join again. The server binds a free port, so two runs of the test at once do not meet.
    /// </summary>
    [AcaciaTest(Host = TestHost.Player, MaxFrames = FrameBudget, TimeoutMilliseconds = TimeBudget)]
    public async Task AServerWelcomesTheClientsTheTestStarts(TestContext test)
    {
        TimeSpan limit = TimeSpan.FromSeconds(60);
        TestInstance server = test.SpawnInstance(
            TestInstanceSpec.Server("server") with
            {
                LaunchValues = new Dictionary<string, string>
                {
                    ["net.listen"] = "quic://127.0.0.1:0",
                    ["net.quic.identity"] = "dev",
                },
            }
        );
        string address = await server.WaitLaunchValue("net.bound.quic", limit);
        string pin = await server.WaitLaunchValue("net.quic.pin", limit);
        TestInstance Join(string name, uint number) =>
            test.SpawnInstance(
                TestInstanceSpec.Client(name) with
                {
                    LaunchValues = new Dictionary<string, string>
                    {
                        ["net.connect"] = address,
                        ["net.quic.trust"] = $"pin:{pin}",
                        ["duel.join"] = number.ToString(System.Globalization.CultureInfo.InvariantCulture),
                    },
                }
            );

        TestInstance first = Join("first", 7);
        Expect.Equal("7:1", await first.WaitLaunchValue("duel.welcome", limit));
        TestInstance second = Join("second", 8);
        Expect.Equal("8:2", await second.WaitLaunchValue("duel.welcome", limit));
        Expect.Equal(TestInstanceRole.Server, server.Role);

        await second.Stop();
        TestInstance again = Join("second", 9);
        Expect.IsFalse(again.TryGetLaunchValue("duel.welcome", out _));
        Expect.Equal("9:3", await again.WaitLaunchValue("duel.welcome", limit));
        Expect.IsTrue(test.TryGetInstance("first", out TestInstance? found) && found.Role == TestInstanceRole.Client);
    }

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
