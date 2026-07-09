using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

/// <summary>
/// A minimal type that references <c>Acacia.Engine</c> (so the compiled fixture
/// carries an engine assembly reference for the marker pass to key on) and holds
/// a method with several statements (so its portable PDB has real sequence
/// points to compare before and after a weave).
/// </summary>
public sealed class SampleFixture
{
    [SerializeField]
    private int _counter;

    /// <summary>Multi-statement body; each statement is a sequence point.</summary>
    public int Accumulate(int amount)
    {
        var next = _counter + amount;
        if (next < 0)
        {
            next = 0;
        }

        _counter = next;
        return _counter;
    }
}
