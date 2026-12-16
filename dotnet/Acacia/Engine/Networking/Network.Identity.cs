namespace Acacia.Engine.Networking;

public static partial class Network
{
    /// <summary>True after the peer's initial replicated state and script attachments are hydrated.</summary>
    public static bool IsPeerReady(ConnectionId peer) => NativeMethods.acacia_net_peer_ready(peer.Raw) != 0;

    public static unsafe bool TryFind(ulong networkId, out Node? node)
    {
        Entity entity = default;
        NetStatus.ThrowIfError(
            NativeMethods.acacia_net_entity_find(networkId, (IntPtr)(&entity)),
            "acacia_net_entity_find"
        );
        node = Node.TryFromEntity(entity);
        return node is not null;
    }

    public static bool TryGetIdentity(Node node, out NetworkIdentity identity)
    {
        ArgumentNullException.ThrowIfNull(node);
        identity = IdentityOf(node.Inner);
        return identity.IsValid;
    }

    /// <summary>
    /// The network id a sent <see cref="EntityRef"/> carries: 0 for no entity or a
    /// dead one. A live entity must be replicated, or the peer could not resolve it.
    /// </summary>
    internal static ulong NetworkIdOf(EntityRef entity)
    {
        if (!entity.IsAlive)
            return 0;
        ulong networkId = IdentityOf(entity.Inner).NetworkId;
        if (networkId == 0)
            throw new InvalidOperationException(
                $"{entity} has no network identity; only replicated entities can be sent."
            );
        return networkId;
    }

    /// <summary>
    /// The local entity with a received network id, or the default reference when this peer has none.
    /// </summary>
    internal static unsafe EntityRef EntityOf(ulong networkId)
    {
        Entity entity = default;
        NetStatus.ThrowIfError(
            NativeMethods.acacia_net_entity_find(networkId, (IntPtr)(&entity)),
            "acacia_net_entity_find"
        );
        return new EntityRef(entity);
    }

    private static unsafe NetworkIdentity IdentityOf(Entity entity)
    {
        FfiNetworkIdentity snapshot = default;
        NetStatus.ThrowIfError(
            NativeMethods.acacia_net_entity_identity(entity, (IntPtr)(&snapshot)),
            "acacia_net_entity_identity"
        );
        return new NetworkIdentity(snapshot.NetworkId, new ConnectionId(snapshot.Owner));
    }

    /// <summary>Transfer ownership on the authority; ConnectionId.None returns ownership to the server.</summary>
    public static void SetOwner(Node node, ConnectionId owner)
    {
        ArgumentNullException.ThrowIfNull(node);
        NetStatus.ThrowIfError(
            NativeMethods.acacia_net_entity_set_owner(node.Inner, owner.Raw),
            "acacia_net_entity_set_owner"
        );
    }

    /// <summary>
    /// Disconnect one connected client on the authority. Inside a script callback the disconnect
    /// applies when the callback commits; a client that is not connected is ignored.
    /// <see cref="ClientDisconnected"/> follows.
    /// </summary>
    public static void Disconnect(ConnectionId peer)
    {
        if (!peer.IsValid)
            throw new ArgumentException("ConnectionId.None does not identify a client.", nameof(peer));
        NetStatus.ThrowIfError(NativeMethods.acacia_net_peer_disconnect(peer.Raw), "acacia_net_peer_disconnect");
    }
}
