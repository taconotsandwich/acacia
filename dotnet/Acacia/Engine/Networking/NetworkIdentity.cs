namespace Acacia.Engine.Networking;

/// <summary>A snapshot of a live entity's replication identity and current owner.</summary>
public readonly record struct NetworkIdentity
{
    internal NetworkIdentity(ulong networkId, ClientId owner)
    {
        NetworkId = networkId;
        Owner = owner;
    }

    public ulong NetworkId { get; }
    public ClientId Owner { get; }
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
            ClientId local = Network.LocalClientId;
            return local.IsValid && Owner == local;
        }
    }
}
