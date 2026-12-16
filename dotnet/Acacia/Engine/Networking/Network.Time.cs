namespace Acacia.Engine.Networking;

public static partial class Network
{
    /// <summary>Read a ready server peer's fresh clock sample. Authorities may use ConnectionId.None.</summary>
    public static bool TryGetTime(ConnectionId peer, out NetworkTime time)
    {
        unsafe
        {
            FfiNetworkTime snapshot = default;
            NetStatus.ThrowIfError(NativeMethods.acacia_net_time(peer.Raw, (IntPtr)(&snapshot)), "acacia_net_time");
            time = new NetworkTime(
                snapshot.ServerTick,
                snapshot.ServerElapsed,
                snapshot.FixedDeltaTime,
                snapshot.RoundTripTime,
                snapshot.SampleAge
            );
            return snapshot.Valid != 0;
        }
    }
}
