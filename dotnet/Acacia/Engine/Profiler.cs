namespace Acacia.Engine;

/// <summary>
/// Provides profiling utilities for measuring performance of gameplay code.
/// Use <see cref="ProfilerScope"/> for automatic scope management via
/// <c>using</c> blocks.
/// </summary>
public static class Profiler
{
    /// <summary>
    /// Begin a named profiling scope. Must be paired with a call to
    /// <see cref="EndScope"/>. Prefer <see cref="ProfilerScope"/> for
    /// automatic pairing.
    /// </summary>
    /// <param name="name">Name of the scope shown in the profiler UI.</param>
    public static unsafe void BeginScope(string name)
    {
        RuntimeReferenceGuards.RequireName(name, nameof(name));
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        fixed (byte* ptr = bytes)
        {
            var status = NativeMethods.acacia_profiler_begin_scope((IntPtr)ptr, (uint)bytes.Length);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Profiler begin scope failed", status));
        }
    }

    /// <summary>
    /// End the most recent profiling scope on this thread.
    /// </summary>
    public static void EndScope()
    {
        var status = NativeMethods.acacia_profiler_end_scope();
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Profiler end scope failed", status));
    }
}

/// <summary>
/// RAII-style profiling scope that calls <see cref="Profiler.EndScope"/> on
/// dispose. Use with a <c>using</c> statement for automatic scope management:
/// <code>
/// using var scope = new ProfilerScope("MyMethod");
/// // ... code to measure ...
/// </code>
/// </summary>
public struct ProfilerScope : IDisposable
{
    /// <summary>
    /// Begin a new profiling scope with the given name.
    /// </summary>
    /// <param name="name">Name of the scope shown in the profiler UI.</param>
    public ProfilerScope(string name)
    {
        Profiler.BeginScope(name);
    }

    /// <summary>
    /// End the profiling scope.
    /// </summary>
    public void Dispose()
    {
        Profiler.EndScope();
    }
}
