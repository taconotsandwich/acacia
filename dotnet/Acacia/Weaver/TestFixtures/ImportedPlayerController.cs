using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

/// <summary>
/// Full-surface concrete script: several callbacks, an execution order, a
/// required component and a required script. It is intentionally fieldless:
/// import weaving may register fieldless scripts, while focused tests inject a
/// serialized field into a staged copy to exercise the fail-closed boundary.
/// </summary>
[ExecutionOrder(42)]
[RequireComponent(typeof(SampleRequiredComponent))]
[RequireComponent(typeof(ImportedSpinner))]
public sealed class ImportedPlayerController : AcaciaScript, IStart, IUpdate, IOnDestroy
{
    public void Start()
    {
    }

    public void Update()
    {
    }

    public void OnDestroy()
    {
    }
}
