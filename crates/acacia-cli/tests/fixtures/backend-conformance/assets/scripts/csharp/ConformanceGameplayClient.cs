#if ACACIA_BROWSER
using System.Diagnostics;
using System.Net.Http;
using System.Net.Http.Json;
using System.Runtime.InteropServices.JavaScript;
using Acacia.Engine;
using Acacia.Engine.Networking;

namespace BackendConformance;

public sealed partial class ConformanceGameplayClient : AcaciaScript, IStart, IUpdate, IOnDestroy
{
    private string TicketUrl = "";
    private string SocketUrl = "";
    private bool Observer;

    [JSImport("globalThis.acaciaConformanceOptions")]
    private static partial string ReadOptions();
    private readonly Stopwatch _elapsed = new();
    private readonly HttpClient _http = new() { Timeout = TimeSpan.FromSeconds(10) };
    private Task<TicketResponse>? _ticket;
    private NetworkCredentials? _credentials;
    private ConformanceActor? _actor;
    private ConnectionId _firstClient;
    private ConnectionId _observer;
    private bool _advertised;
    private ConformanceActor? _observerActor;
    private uint _reported;
    private ulong _watched;
    private bool _sawHidden;
    private bool _sawReentry;
    private ulong _retired;
    private uint _moveTick;
    private ulong _transferred;
    private ulong _nonce;
    private int _phase;
    private bool _saw100;
    private bool _saw12;
    private bool _sawTransfer;
    private string? _error;
    private bool _finished;

    public void Start()
    {
        GameplayClientOptions options = System.Text.Json.JsonSerializer.Deserialize(
            ReadOptions(), ConformanceJsonContext.Default.GameplayClientOptions)
            ?? throw new InvalidOperationException("Missing browser fixture configuration.");
        TicketUrl = options.TicketUrl;
        SocketUrl = options.SocketUrl;
        Observer = options.Observer;
        _elapsed.Start();
        _nonce = Observer ? ulong.MaxValue - 1 : ulong.MaxValue;
        Network.ConnectionError += OnError;
        BeginJoin();
    }

    private void BeginJoin() => _ticket = FetchTicket();

    private async Task<TicketResponse> FetchTicket()
    {
        using HttpResponseMessage response = await _http.PostAsJsonAsync(
            TicketUrl, new TicketRequest(_nonce), ConformanceJsonContext.Default.TicketRequest);
        response.EnsureSuccessStatusCode();
        return await response.Content.ReadFromJsonAsync(ConformanceJsonContext.Default.TicketResponse)
            ?? throw new InvalidOperationException("Missing join ticket.");
    }

    public void Update()
    {
        if (_finished) return;
        try
        {
            if (_error is not null) throw new InvalidOperationException(_error);
            if (_elapsed.Elapsed > TimeSpan.FromSeconds(90))
                throw new TimeoutException($"Gameplay phase {_phase} timed out: {DiagnosticState()}; {Network.LastErrorDetail}");
            if (_ticket is { IsCompleted: true })
            {
                TicketResponse ticket = _ticket.GetAwaiter().GetResult();
                _ticket = null;
                _credentials?.Dispose();
                _credentials = NetworkCredentials.JoinTicket(ticket.Ticket);
                Network.StartClient(NetworkClientOptions.WebSocket(
                    NetworkEndpoint.WebSocket(new Uri(SocketUrl)), _credentials));
            }
            if (_phase == 9)
            {
                if (Network.Connections.Count == 0 && ConformanceActor.Clients.Count == 0)
                    Complete(null);
                return;
            }
            if (_phase == 7)
            {
                if (Network.Connections.Count != 0 || ConformanceActor.Clients.Count != 0) return;
                _nonce -= 2;
                BeginJoin();
                _phase = 8;
                return;
            }
            if (!Network.IsClient || Network.Connections.Count == 0) return;
            ConnectionId server = Network.Connections.First();
            if (!Network.IsPeerReady(server) || !Network.TryGetTime(server, out _)) return;
            foreach (ConformanceActor actor in ConformanceActor.Clients)
                VerifyHydration(actor);
            if (Observer) Observe();
            else Drive();
        }
        catch (Exception error)
        {
            Complete(error.ToString());
        }
    }

    private string DiagnosticState()
    {
        string peers = string.Join(",", Network.Connections.Select(peer =>
            $"{peer}:ready={Network.IsPeerReady(peer)}:clock={Network.TryGetTime(peer, out _)}"));
        string actors = string.Join(",", ConformanceActor.Clients.Select(actor =>
            $"{Identity(actor).NetworkId}:owner={Identity(actor).Owner}:observer={actor.Observer}:moves={actor.Moves}"));
        return $"client={Network.IsClient} local={Network.LocalClientId} peers=[{peers}] advertised={_advertised} actors=[{actors}]";
    }

    private static NetworkIdentity Identity(ConformanceActor actor)
    {
        Require(Network.TryGetIdentity(actor.Node, out NetworkIdentity identity), "missing actor identity");
        Require(Network.TryFind(identity.NetworkId, out Node? found) && actor.Node.Equals(found), "network lookup mismatch");
        return identity;
    }

    private static void VerifyHydration(ConformanceActor actor)
    {
        Require(actor.IsAlive && actor.AwakeHealth == 120, "Awake did not see the initial health");
        Require(actor.Node.ChildCount == 1 && actor.Node.Equals(actor.Node.GetChild(0).Parent),
            "actor hierarchy was not hydrated");
        Identity(actor);
    }

    private ConformanceActor? Owned() =>
        ConformanceActor.Clients.FirstOrDefault(actor => Identity(actor).IsOwner);

    private void Drive()
    {
        switch (_phase)
        {
            case 0:
                _actor = Owned();
                ConformanceActor? observer = ConformanceActor.Clients.FirstOrDefault(actor => actor.Observer);
                if (_actor is null || observer is null || ConformanceActor.Clients.Count < 3) return;
                _observer = Identity(observer).Owner;
                _firstClient = Network.LocalClientId;
                _moveTick = (uint)Time.FixedTickCount;
                _actor.SendMove(200);
                _phase = 1;
                break;
            case 1:
                if (!Ack(_moveTick, 100, 1)) return;
                Require(_actor!.PeakPrediction == 200, "local input did not predict");
                _phase = 2;
                break;
            case 2:
                if (ObserverProgress() < 1) return;
                // One input per fixed step: wait for the step after the first move.
                if ((uint)Time.FixedTickCount == _moveTick) return;
                ConformanceActor other = ConformanceActor.Clients.First(actor => actor.Observer);
                bool rejected = false;
                try { other.SendMove(99); }
                catch (NetException error) when (error.Error is NetError.Conflict) { rejected = true; }
                Require(rejected, "non-owner input was accepted");
                _moveTick = (uint)Time.FixedTickCount;
                _actor!.SendMove(12);
                _phase = 3;
                break;
            case 3:
                if (!Ack(_moveTick, 12, 2)) return;
                _phase = 4;
                break;
            case 4:
                if (ObserverProgress() < 2) return;
                _actor!.SendSetHidden(true);
                _phase = 10;
                break;
            case 10:
                if (ObserverProgress() < 3) return;
                _actor!.SendSetHidden(false);
                _phase = 11;
                break;
            case 11:
                if (ObserverProgress() < 4) return;
                _retired = Identity(_actor!).NetworkId;
                _actor!.SendRetire();
                _phase = 5;
                break;
            case 5:
                if (Network.TryFind(_retired, out _)) return;
                _actor = Owned();
                if (_actor is null) return;
                Require(Identity(_actor).NetworkId != _retired && _actor.Moves == 0, "respawn reused old state");
                _actor.SendHandOff(_observer.ToString());
                _phase = 6;
                break;
            case 6:
                if (_actor!.Transfers != 1 || Identity(_actor).IsOwner) return;
                if (ObserverProgress() < 5) return;
                Network.Stop();
                _phase = 7;
                break;
            case 8:
                _actor = Owned();
                if (_actor is null) return;
                Require(Network.LocalClientId != _firstClient, "reconnect retained its old session identity");
                Require(_actor.Moves == 0 && _actor.Health == 120, "reconnect retained old actor state");
                Require(!Network.TryGetInputAck(_actor, out _), "reconnect retained old input acknowledgment");
                Network.Stop();
                _phase = 9;
                break;
        }
    }

    private static uint ObserverProgress() =>
        ConformanceActor.Clients.FirstOrDefault(actor => actor.Observer)?.Observed ?? 0;

    private bool Ack(uint sequence, float position, uint moves)
    {
        if (_actor is null || !Network.TryGetInputAck(_actor, out NetworkInputAck ack)
            || ack.Sequence != sequence) return false;
        Require(ack.ServerTick > 0 && ack.SnapshotSequence > 0, "input has no authoritative timestamp");
        Require(_actor.Position == position && _actor.Moves == moves, "input did not reconcile");
        return true;
    }

    private void Observe()
    {
        if (!_advertised && Owned() is ConformanceActor owned)
        {
            _observerActor = owned;
            owned.SendAdvertiseObserver();
            _advertised = true;
        }
        foreach (ConformanceActor actor in ConformanceActor.Clients)
        {
            if (actor.Moves == 1 && Math.Abs(actor.Position - 100) < 0.01) _saw100 = true;
            if (actor.Moves == 2 && Math.Abs(actor.Position - 12) < 0.01)
            {
                _saw12 = true;
                _watched = Identity(actor).NetworkId;
                if (_sawHidden)
                {
                    Require(actor.AwakeMoves == 2, "visibility re-entry did not hydrate current state before Awake");
                    _sawReentry = true;
                }
            }
            if (actor.Transfers == 1 && Identity(actor).IsOwner)
            {
                _sawTransfer = true;
                _transferred = Identity(actor).NetworkId;
            }
        }
        if (_reported == 0 && _saw100) ReportObservation(1);
        if (_reported == 1 && _saw12) ReportObservation(2);
        if (_reported == 2 && _watched != 0 && !Network.TryFind(_watched, out _))
        {
            _sawHidden = true;
            ReportObservation(3);
        }
        if (_reported == 3 && _sawReentry) ReportObservation(4);
        if (_reported == 4 && _sawTransfer) ReportObservation(5);
        if (_saw100 && _saw12 && _sawTransfer && _sawHidden && _sawReentry
            && _transferred != 0 && !Network.TryFind(_transferred, out _))
        {
            Require(ConformanceActor.DestroyedClients >= 3, "missing actor destruction callbacks");
            Network.Stop();
            _phase = 9;
        }
    }

    private void ReportObservation(uint stage)
    {
        _observerActor!.SendReportObservation(stage);
        _reported = stage;
    }

    private void OnError(ConnectionId client, NetError error) =>
        _error = $"Connection {client} failed: {error}; {Network.LastErrorDetail}";

    private void Complete(string? error)
    {
        if (_finished) return;
        _finished = true;
        Network.ConnectionError -= OnError;
        try { Network.Stop(); }
        catch (Exception stopError) { error ??= stopError.ToString(); }
        var result = new GameplayClientResult(error is null, Observer, _phase,
            _saw100, _saw12, _sawTransfer, _sawHidden, _sawReentry, ConformanceActor.DestroyedClients, error);
        Console.WriteLine("ACACIA_GAMEPLAY_CLIENT " +
            System.Text.Json.JsonSerializer.Serialize(result, ConformanceJsonContext.Default.GameplayClientResult));
    }

    private static void Require(bool condition, string error)
    {
        if (!condition) throw new InvalidOperationException(error);
    }

    public void OnDestroy()
    {
        Network.ConnectionError -= OnError;
        _http.Dispose();
        _credentials?.Dispose();
    }
}
#endif
