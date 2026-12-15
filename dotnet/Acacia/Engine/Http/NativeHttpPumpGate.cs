#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

internal sealed class NativeHttpPumpGate
{
    private readonly SemaphoreSlim _gate = new(1, 1);

    internal bool TryEnter() => _gate.Wait(0);

    internal bool Enter(TimeSpan timeout, CancellationToken cancellationToken) =>
        _gate.Wait(timeout, cancellationToken);

    internal void Exit() => _gate.Release();
}
#endif
