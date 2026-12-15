
namespace Acacia.Engine.Networking;

internal sealed class NativeNetBackendLifecycle : INativeNetBackendLifecycle
{
    internal static readonly NativeNetBackendLifecycle Instance = new();

    private NativeNetBackendLifecycle()
    {
    }

    public void Stop()
    {
        uint status = NativeMethods.acacia_net_stop();
        NetStatus.ThrowIfError(status, "acacia_net_stop");
    }

    public void RevokeValidator(ulong validatorLease)
    {
        uint status = NativeMethods.acacia_net_managed_validator_revoke(validatorLease);
        NetStatus.ThrowIfError(status, "acacia_net_managed_validator_revoke");
    }
}
