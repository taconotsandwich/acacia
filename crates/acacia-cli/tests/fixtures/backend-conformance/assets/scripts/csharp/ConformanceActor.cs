using System.Numerics;
using Acacia.Engine;
using Acacia.Engine.Networking;

namespace BackendConformance;

[NetworkContract("Acacia.Conformance.Actor")]
public sealed partial class ConformanceActor : AcaciaScript, IAwake, IOnDestroy
{
    [Replicated(predict: true, interpolate: true)] public float Position;
    [Replicated] public int Health;
    [Replicated] public uint Moves;
    [Replicated] public uint Transfers;
    [Replicated] public bool Observer;
    [Replicated] public uint Observed;
    public int AwakeHealth { get; private set; }
    public uint AwakeMoves { get; private set; }
    public float PeakPrediction { get; private set; }
    internal static readonly List<ConformanceActor> Clients = [];
    internal static int DestroyedClients;

    public void Awake()
    {
        AwakeHealth = Health;
        AwakeMoves = Moves;
        if (Network.IsClient) Clients.Add(this);
    }

    public void OnDestroy()
    {
        if (Clients.Remove(this)) DestroyedClients++;
    }

    [ServerRpc(Predict = true)]
    private void Move(RpcContext context, float position)
    {
        Position = context.Phase == RpcPhase.Authority ? Math.Clamp(position, -100, 100) : position;
        if (context.Phase == RpcPhase.Authority) Moves++;
        else PeakPrediction = Math.Max(PeakPrediction, Position);
    }

    [ServerRpc]
    private void Retire() => Node.Destroy();

    [ServerRpc]
    private void AdvertiseObserver() => Observer = true;

    [ServerRpc]
    private void ReportObservation(uint stage)
    {
        if (stage is < 1 or > 5) throw new ArgumentOutOfRangeException(nameof(stage));
        Observed = Math.Max(Observed, stage);
    }

    [ServerRpc]
    private void SetHidden(bool hidden) => NetworkInterest.Track(
        Node, Vector3.Zero, hidden ? NetworkVisibility.OwnerOnly : NetworkVisibility.Always);

    [ServerRpc]
    private void HandOff(RpcContext context, string target)
    {
        ConnectionId peer = Network.Connections.FirstOrDefault(candidate => candidate.ToString() == target);
        if (peer == context.Sender || !peer.IsValid)
            throw new InvalidOperationException("Hand-off requires another connected client.");
        Network.SetOwner(Node, peer);
        Transfers++;
    }
}
