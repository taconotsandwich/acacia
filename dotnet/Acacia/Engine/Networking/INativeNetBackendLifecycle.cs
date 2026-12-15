
namespace Acacia.Engine.Networking;

internal interface INativeNetBackendLifecycle
{
    void Stop();
    void RevokeValidator(ulong validatorLease);
}
