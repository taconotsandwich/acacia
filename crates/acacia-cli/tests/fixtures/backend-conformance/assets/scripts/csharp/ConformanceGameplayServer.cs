using Acacia.Engine;
using Acacia.Engine.Networking;

namespace BackendConformance;

public sealed partial class ConformanceGameplayServer : AcaciaScript, IUpdate, IOnDestroy
{
    public AssetRef<NodeAsset> ActorAsset;
    private AssetHandle<NodeAsset>? _asset;
    private readonly Dictionary<ConnectionId, Node> _actors = [];

    public void Update()
    {
        if (!Network.IsServer || ActorAsset.IsEmpty) return;
        _asset ??= Assets.Load(ActorAsset);
        if (!_asset.IsLoaded) return;
        foreach ((ConnectionId peer, Node actor) in _actors.ToArray())
        {
            if (Network.Connections.Contains(peer) && actor.IsAlive) continue;
            if (actor.IsAlive) actor.Destroy();
            _actors.Remove(peer);
        }
        foreach (ConnectionId peer in Network.Connections)
        {
            if (!Network.IsPeerReady(peer) || _actors.ContainsKey(peer)) continue;
            Node actor = World.Spawn(_asset.Asset);
            Network.SetOwner(actor, peer);
            NetworkInterest.Track(actor, System.Numerics.Vector3.Zero, NetworkVisibility.Always);
            _actors.Add(peer, actor);
        }
    }

    public void OnDestroy()
    {
        _asset?.Dispose();
        _asset = null;
        _actors.Clear();
    }
}
