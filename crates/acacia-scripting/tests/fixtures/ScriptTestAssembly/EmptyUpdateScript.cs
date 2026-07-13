using Acacia.Engine;

namespace ScriptTestAssembly;

public sealed class EmptyUpdateScript : AcaciaScript, IUpdate
{
    private static int _updateCount;

    internal static int UpdateCount => _updateCount;

    internal static void Reset() => _updateCount = 0;

    public void Update() => _updateCount++;
}
