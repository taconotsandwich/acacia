namespace Acacia.Engine.Tests;

internal sealed partial class ManagedHandleDisableOnlyScript : AcaciaScript, IOnDisable
{
    internal int DisableCount { get; private set; }

    protected override ulong WovenScriptLayoutId => 0x4d48_444f;

    public void OnDisable() => DisableCount++;
}
