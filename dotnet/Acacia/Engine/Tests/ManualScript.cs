namespace Acacia.Engine.Tests;

// Top-level AcaciaScript so the BehaviourRegistrationGenerator (which
// the test csproj now wires up as an Analyzer; see csproj for rationale)
// accepts it.
internal partial class ManualScript : AcaciaScript
{
    public float Speed;
}
