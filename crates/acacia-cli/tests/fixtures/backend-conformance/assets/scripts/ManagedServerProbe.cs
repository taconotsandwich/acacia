using Acacia.Engine;
using Acacia.Engine.Networking;

namespace BackendConformance;

public sealed partial class ManagedServerProbe : AcaciaScript, IUpdate
{
    [Replicated] public uint Ticks;

    public void Update()
    {
        if (!Network.IsServer) return;
        Ticks++;
        if (Ticks == 1) Console.WriteLine("ACACIA_SCRIPT_PROBE managed tick=1");
    }
}
