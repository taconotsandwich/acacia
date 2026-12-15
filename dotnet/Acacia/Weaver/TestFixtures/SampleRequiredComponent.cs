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
