using System.Runtime.InteropServices;

namespace Acacia.Engine.Networking;

/// <summary>The input confirmed by the complete script state applied in the same snapshot.</summary>
public readonly record struct NetworkInputAck(ulong SnapshotSequence, uint Sequence, ulong ServerTick);

[StructLayout(LayoutKind.Sequential)]
internal struct FfiNetworkInputAck
{
    public ulong SnapshotSequence;
    public ulong Sequence;
    public ulong ServerTick;
    public ulong Valid;
}

public static partial class Network
{
    /// <summary>
    /// Acknowledge the current owner-only server RPC after its callback commits.
    /// Its InputTick, the client's fixed step number when it sent the call, must advance
    /// for this script attachment, so a client sends at most one input per fixed step.
    /// Throws a <see cref="NetException"/> with <see cref="NetError.Conflict"/> when the
    /// tick does not advance.
    /// </summary>
    public static void AcknowledgeInput() =>
        NetStatus.ThrowIfError(NativeMethods.acacia_net_acknowledge_input(), "Acknowledge input");

    /// <summary>Read the input confirmed by this script's latest applied authoritative state.</summary>
    public static unsafe bool TryGetInputAck(AcaciaScript script, out NetworkInputAck acknowledgment)
    {
        ArgumentNullException.ThrowIfNull(script);
        FfiNetworkInputAck value = default;
        NetStatus.ThrowIfError(NativeMethods.acacia_net_input_ack(
            script.Entity.Inner, script.ScriptTypeId, script.AttachmentIdentity, (IntPtr)(&value)),
            "Read input acknowledgment");
        acknowledgment = new NetworkInputAck(value.SnapshotSequence, checked((uint)value.Sequence), value.ServerTick);
        return value.Valid != 0;
    }
}
