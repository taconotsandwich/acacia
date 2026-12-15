namespace Acacia.Engine.Tests;

internal sealed partial class ManagedHandleLifecycleCallbackScript :
    AcaciaScript,
    IOnEnable,
    IOnDisable
{
    internal int EnableCount { get; private set; }
    internal int DisableCount { get; private set; }

    protected override ulong WovenScriptLayoutId => 0x4d48_4c43;

    public void OnEnable() => EnableCount++;

    public void OnDisable() => DisableCount++;
}
