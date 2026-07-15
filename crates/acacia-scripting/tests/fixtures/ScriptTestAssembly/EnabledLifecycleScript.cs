using Acacia.Engine;

namespace ScriptTestAssembly;

public sealed partial class EnabledLifecycleScript : AcaciaScript, IUpdate, IOnDisable
{
    internal static int UpdateCount { get; private set; }
    internal static int DisableCount { get; private set; }

    public void Update()
    {
        UpdateCount++;
        Enabled = false;
    }

    public void OnDisable()
    {
        DisableCount++;
    }

    internal static void Reset()
    {
        UpdateCount = 0;
        DisableCount = 0;
    }
}
