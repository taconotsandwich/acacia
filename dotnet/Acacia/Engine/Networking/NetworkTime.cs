using System.Runtime.InteropServices;

namespace Acacia.Engine.Networking;

/// <summary>A confirmed authority sample. Durations are seconds; ServerTick is never extrapolated.</summary>
public readonly record struct NetworkTime(
    ulong ServerTick,
    double ServerElapsed,
    double FixedDeltaTime,
    double RoundTripTime,
    double SampleAge)
{
    /// <summary>Assumes symmetric transit time. Use ServerTick for authoritative ordering.</summary>
    public double EstimatedServerElapsed => ServerElapsed + RoundTripTime * 0.5 + SampleAge;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiNetworkTime
{
    public ulong ServerTick;
    public double ServerElapsed;
    public double FixedDeltaTime;
    public double RoundTripTime;
    public double SampleAge;
    public ulong Valid;
}

public static partial class Network
{
    /// <summary>Read a ready server peer's fresh clock sample. Authorities may use ClientId.None.</summary>
    public static bool TryGetTime(ClientId peer, out NetworkTime time)
    {
        unsafe
        {
            FfiNetworkTime snapshot = default;
            NetStatus.ThrowIfError(NativeMethods.acacia_net_time(peer.Raw, (IntPtr)(&snapshot)), "acacia_net_time");
            time = new NetworkTime(snapshot.ServerTick, snapshot.ServerElapsed,
                snapshot.FixedDeltaTime, snapshot.RoundTripTime, snapshot.SampleAge);
            return snapshot.Valid != 0;
        }
    }
}
