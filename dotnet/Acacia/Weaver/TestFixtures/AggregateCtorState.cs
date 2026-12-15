using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public struct AggregateCtorState
{
    public int Value;

    [NonSerialized]
    public int Sentinel;

    public AggregateCtorState()
    {
        Value = 0;
        Sentinel = 41;
    }
}
