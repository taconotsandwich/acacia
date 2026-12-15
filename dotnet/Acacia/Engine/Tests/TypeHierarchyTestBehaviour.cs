namespace Acacia.Engine.Tests;

// Top-level (non-`file`-scoped) so the BehaviourRegistrationGenerator
// can reference it from the generated `ScriptSerializer.g.cs`. Renamed
// to avoid colliding with other test fixtures' AcaciaScript types.
internal sealed partial class TypeHierarchyTestBehaviour : AcaciaScript, IUpdate
{
    public void Update() { }
}
