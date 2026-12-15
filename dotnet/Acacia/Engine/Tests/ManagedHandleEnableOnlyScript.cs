namespace Acacia.Engine.Tests;

internal sealed partial class ManagedHandleEnableOnlyScript : AcaciaScript, IOnEnable
{
    internal int EnableCount { get; private set; }

    protected override ulong WovenScriptLayoutId => 0x4d48_454f;

    public void OnEnable() => EnableCount++;
}
