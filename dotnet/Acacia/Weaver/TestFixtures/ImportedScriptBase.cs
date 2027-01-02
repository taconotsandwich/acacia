using Acacia.Engine;
using Acacia.Engine.Zones;

namespace Acacia.Weaver.TestFixtures;

// These types make the compiled TestFixtures.dll the exact shape of a prebuilt
// third-party game library: it references Acacia.Engine and contains concrete
// AcaciaScript subclasses, but the source generator never ran over it, so there
// is no AcaciaGeneratedModule facade and no ScriptRegistration. The import weaver
// synthesizes both from this IL. See WeaverTests import-mode cases.

/// <summary>
/// Abstract base script (excluded from registration) that already implements a
/// callback interface and requires a component, so a derived concrete script
/// inherits both and the weaver must collect them from the base chain.
/// </summary>
[RequireComponent(typeof(Zone3D))]
public abstract class ImportedScriptBase : AcaciaScript, IUpdate
{
    public void Update() { }
}
