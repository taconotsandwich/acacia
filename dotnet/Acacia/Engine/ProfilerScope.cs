namespace Acacia.Engine;

/// <summary>
/// RAII-style profiling scope that calls <see cref="Profiler.EndScope"/> on
/// dispose. Use with a <c>using</c> statement for automatic scope management:
/// <code>
/// using var scope = Profiler.Scope("MyMethod");
/// // ... code to measure ...
/// </code>
/// </summary>
public readonly struct ProfilerScope : IDisposable
{
    private readonly bool _active;

    /// <summary>
    /// Begin a new profiling scope with the given name.
    /// </summary>
    /// <param name="name">Name of the scope shown in the profiler UI.</param>
    public ProfilerScope(string name)
    {
        Profiler.BeginScope(name);
        _active = true;
    }

    /// <summary>
    /// End the profiling scope.
    /// </summary>
    public void Dispose()
    {
        if (_active)
            Profiler.EndScope();
    }
}
