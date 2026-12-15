namespace Acacia.Engine.Tests;

// Top-level AcaciaScript. Previously the test nested this inside
// `MarshalHelperTests` and got away with it because the SG was not being
// run against the test assembly; the test csproj now references the SG as
// an Analyzer (matching Acacia.Engine.csproj), which surfaces ACACIA005
// (nested AcaciaScript types). The type is `internal` so the SG-emitted
// serializer can reference it by qualified name.
internal partial class MarshalHelperTestBehaviour : AcaciaScript
{
    public int Value { get; set; }
}
