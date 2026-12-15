using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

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
