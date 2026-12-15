using System.Runtime.InteropServices;

namespace Acacia.Engine.Networking;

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
