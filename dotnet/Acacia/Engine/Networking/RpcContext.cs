namespace Acacia.Engine.Networking;

/// <summary>What the engine knows about the script RPC that runs. Only the engine makes one.</summary>
public readonly record struct RpcContext
{
    internal RpcContext(
        ConnectionId sender,
        Entity entity,
        ulong networkEntity,
        ulong sequence,
        uint inputTick,
        ulong receivedFrame,
        RpcPhase phase
    )
    {
        Sender = sender;
        Entity = entity;
        NetworkEntity = networkEntity;
        Sequence = sequence;
        InputTick = inputTick;
        ReceivedFrame = receivedFrame;
        Phase = phase;
    }

    /// <summary>The connection that sent the RPC, as the engine authenticated it.</summary>
    public ConnectionId Sender { get; }

    /// <summary>The entity whose script runs the RPC.</summary>
    public Entity Entity { get; }

    /// <summary>The network id of <see cref="Entity"/>, which every peer shares.</summary>
    public ulong NetworkEntity { get; }

    /// <summary>The place of the RPC among those of its sender. It rises with each one.</summary>
    public ulong Sequence { get; }

    /// <summary>The fixed step the sender was in, or the last one before it.</summary>
    public uint InputTick { get; }

    /// <summary>The frame of this peer in which the RPC arrived.</summary>
    public ulong ReceivedFrame { get; }

    /// <summary>Whether the RPC runs with authority, as a prediction or as a replay of one.</summary>
    public RpcPhase Phase { get; }
}
