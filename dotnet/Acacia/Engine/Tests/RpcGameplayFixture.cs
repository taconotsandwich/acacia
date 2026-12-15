using Acacia.Engine.Networking;

namespace Acacia.Engine.Tests;

[NetworkContract("Game.Player")]
public sealed partial class RpcGameplayFixture : AcaciaScript
{
    public int Calls { get; private set; }
    public RpcContext LastContext { get; private set; }
    public ulong Number { get; private set; }
    public byte[] Values { get; private set; } = [];
    public List<int> Deltas { get; private set; } = [];

    [ServerRpc]
    private void Apply(RpcContext context, ulong number, byte[] values, List<int> deltas)
    {
        Calls++;
        LastContext = context;
        Number = number;
        Values = values;
        Deltas = deltas;
    }
}
