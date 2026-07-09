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
/// callback interface, so a derived concrete script inherits the callback and
/// the weaver must collect it from the base chain.
/// </summary>
public abstract class ImportedScriptBase : AcaciaScript, IUpdate
{
    public void Update()
    {
    }
}

/// <summary>
/// Full-surface concrete script: several callbacks, an execution order, a
/// required component, disallow-multiple, and serialized fields (the surface the
/// import weaver loudly reports it cannot sync yet).
/// </summary>
[ExecutionOrder(42)]
[RequireComponent(typeof(SampleRequiredComponent))]
[DisallowMultipleComponent]
public sealed class ImportedPlayerController : AcaciaScript, IStart, IUpdate, IOnDestroy
{
    [SerializeField]
    private int _health;

    public float Speed;

    public void Start()
    {
        _health = 100;
    }

    public void Update()
    {
        _health += (int)Speed;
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
