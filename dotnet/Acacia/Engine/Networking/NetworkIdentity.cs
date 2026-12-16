namespace Acacia.Engine.Networking;

/// <summary>A snapshot of a live entity's replication identity and current owner.</summary>
public readonly record struct NetworkIdentity
{
    internal NetworkIdentity(ulong networkId, ConnectionId owner)
    {
        NetworkId = networkId;
        Owner = owner;
    }

    public ulong NetworkId { get; }
    public ConnectionId Owner { get; }
    public bool IsValid => NetworkId != 0;
    public bool IsServer => Network.IsServer;
    public bool IsClient => Network.IsClient;
    public bool IsOwner
    {
        get
        {
            if (!IsValid)
                return false;
            if (Network.IsServer && !Owner.IsValid)
                return true;
            ConnectionId local = Network.LocalClientId;
            return local.IsValid && Owner == local;
        }
    }
}
