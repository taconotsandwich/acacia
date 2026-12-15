namespace Acacia.Engine.Tests;

internal sealed partial class DispatchPacketAttachmentLifecycleScript : AcaciaScript,
    IAwake,
    IOnEnable
{
    internal static ScriptOwnerKey? AwakeOwner;
    internal static ScriptOwnerKey? EnableOwner;

    protected override ulong WovenScriptLayoutId => 0xda02;

    public void Awake() => AwakeOwner = PacketOwnerKey;

    public void OnEnable() => EnableOwner = PacketOwnerKey;
}
