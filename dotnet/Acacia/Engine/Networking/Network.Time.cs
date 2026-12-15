namespace Acacia.Engine.Networking;

public static partial class Network
{
    /// <summary>Read a ready server peer's fresh clock sample. Authorities may use ClientId.None.</summary>
    public static bool TryGetTime(ClientId peer, out NetworkTime time)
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
