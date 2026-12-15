using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

/// <summary>
/// Abstract base script (excluded from registration) that already implements a
/// callback interface and requires a component, so a derived concrete script
/// inherits both and the weaver must collect them from the base chain.
/// </summary>
[RequireComponent(typeof(SampleRequiredComponent))]
public abstract class ImportedScriptBase : AcaciaScript, IUpdate
{
    public void Update()
    {
    }
}
