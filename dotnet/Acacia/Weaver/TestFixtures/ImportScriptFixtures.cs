using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

// These types make the compiled TestFixtures.dll the exact shape of a prebuilt
// third-party game library: it references Acacia.Engine and contains concrete
// AcaciaScript subclasses, but the source generator never ran over it, so there
// is no AcaciaGeneratedModule facade and no ScriptRegistration. The import weaver
// synthesizes both from this IL. See WeaverTests import-mode cases.

/// <summary>A component referenced by <c>[RequireComponent]</c>; not a script.</summary>
public sealed class SampleRequiredComponent : Component
{
}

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

/// <summary>
/// Minimal concrete script deriving from the abstract base (inherits IUpdate) and
/// adding its own IAwake callback.
/// </summary>
public sealed class ImportedSpinner : ImportedScriptBase, IAwake
{
    public void Awake()
    {
    }
}
