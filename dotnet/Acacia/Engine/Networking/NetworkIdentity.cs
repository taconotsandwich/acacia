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
            if (!IsValid) return false;
            if (Network.IsServer && !Owner.IsValid) return true;
            ClientId local = Network.LocalClientId;
            return local.IsValid && Owner == local;
        }
    }
}

public static partial class Network
{
    /// <summary>True after the peer's initial replicated state and script attachments are hydrated.</summary>
    public static bool IsPeerReady(ClientId peer) => NativeMethods.acacia_net_peer_ready(peer.Raw) != 0;

    public static bool TryFind(ulong networkId, out Node? node)
    {
        NetStatus.ThrowIfError(NativeMethods.acacia_net_entity_find(networkId, out Entity entity), "acacia_net_entity_find");
        node = Node.TryFromEntity(entity);
        return node is not null;
    }

    public static bool TryGetIdentity(Node node, out NetworkIdentity identity)
    {
        ArgumentNullException.ThrowIfNull(node);
        unsafe
        {
            FfiNetworkIdentity snapshot = default;
            NetStatus.ThrowIfError(NativeMethods.acacia_net_entity_identity(node.Inner, (IntPtr)(&snapshot)), "acacia_net_entity_identity");
            identity = new NetworkIdentity(snapshot.NetworkId, new ClientId(snapshot.Owner));
            return identity.IsValid;
        }
    }

    /// <summary>Transfer ownership on the authority; ClientId.None returns ownership to the server.</summary>
    public static void SetOwner(Node node, ClientId owner)
    {
        ArgumentNullException.ThrowIfNull(node);
        NetStatus.ThrowIfError(NativeMethods.acacia_net_entity_set_owner(node.Inner, owner.Raw), "acacia_net_entity_set_owner");
    }

    /// <summary>
    /// Disconnect one connected client on the authority. Inside a script callback the disconnect
    /// applies when the callback commits; a client that is not connected is ignored.
    /// <see cref="ClientDisconnected"/> follows.
    /// </summary>
    public static void Disconnect(ClientId peer)
    {
        if (!peer.IsValid)
            throw new ArgumentException("ClientId.None does not identify a client.", nameof(peer));
        NetStatus.ThrowIfError(NativeMethods.acacia_net_peer_disconnect(peer.Raw), "acacia_net_peer_disconnect");
    }
}
