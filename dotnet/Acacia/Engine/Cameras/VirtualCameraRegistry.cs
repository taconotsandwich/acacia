namespace Acacia.Engine.Cameras;

/// <summary>
/// Thread-safe process-wide registry for enabled virtual cameras.
/// </summary>
internal sealed class VirtualCameraRegistry<TCam>
    where TCam : class
{
    private readonly List<TCam> _all = new();
    private readonly object _lock = new();

    internal IReadOnlyList<TCam> All => _all;

    internal void Register(TCam camera)
    {
        lock (_lock)
        {
            if (!_all.Contains(camera))
                _all.Add(camera);
        }
    }

    internal void Deregister(TCam camera)
    {
        lock (_lock)
        {
            _all.Remove(camera);
        }
    }

    internal void Reset()
    {
        lock (_lock)
        {
            _all.Clear();
        }
    }
}
