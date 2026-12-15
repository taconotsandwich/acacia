using System.Reflection;
using System.Runtime.InteropServices;
using System.Text.Json;
using BenchmarkDotNet.Attributes;

namespace Acacia.Engine.Benchmarks;

internal static class FixedWork
{
    private const int WarmupInvocations = 32;

    internal static int Run(string[] args)
    {
        try
        {
            if (args is not ["--case", string caseId] || string.IsNullOrWhiteSpace(caseId))
                throw new ArgumentException("usage: Acacia.Engine.Benchmarks --case <exact case id>");

            MethodInfo[] matches = typeof(FixedWork)
                .Assembly.GetTypes()
                .SelectMany(type => type.GetMethods(BindingFlags.Public | BindingFlags.Instance))
                .Where(method => method.GetCustomAttribute<BenchmarkAttribute>()?.Description == caseId)
                .ToArray();
            if (matches.Length != 1)
                throw new InvalidOperationException(
                    $"Expected one benchmark declared as '{caseId}', found {matches.Length}."
                );

            MethodInfo benchmark = matches[0];
            Type type = benchmark.DeclaringType
                ?? throw new InvalidOperationException("The benchmark has no declaring type.");
            object instance = Activator.CreateInstance(type)
                ?? throw new InvalidOperationException($"Could not instantiate {type.FullName}.");
            IInvocation invoke = CreateInvocation(instance, benchmark);
            Action[] setup = Hooks<GlobalSetupAttribute>(instance, benchmark);
            Action[] iterationSetup = Hooks<IterationSetupAttribute>(instance, benchmark);
            Action[] cleanup = Hooks<GlobalCleanupAttribute>(instance, benchmark);
            using var callgrind = new Callgrind();

            InLifecycle(setup, cleanup, () =>
            {
                for (int iteration = 0; iteration < WarmupInvocations; iteration++)
                {
                    InvokeHooks(iterationSetup);
                    invoke.Invoke();
                }
                invoke.KeepAlive();
            });

            InLifecycle(setup, cleanup, () =>
            {
                InvokeHooks(iterationSetup);
                GC.Collect(GC.MaxGeneration, GCCollectionMode.Forced, blocking: true, compacting: true);
                GC.WaitForPendingFinalizers();
                GC.Collect(GC.MaxGeneration, GCCollectionMode.Forced, blocking: true, compacting: true);

                int generation0 = GC.CollectionCount(0);
                int generation1 = GC.CollectionCount(1);
                int generation2 = GC.CollectionCount(2);
                long allocatedBefore = GC.GetAllocatedBytesForCurrentThread();
                callgrind.Start();
                try
                {
                    invoke.Invoke();
                }
                finally
                {
                    callgrind.Stop();
                }
                long allocatedBytes = GC.GetAllocatedBytesForCurrentThread() - allocatedBefore;
                int collected0 = GC.CollectionCount(0) - generation0;
                int collected1 = GC.CollectionCount(1) - generation1;
                int collected2 = GC.CollectionCount(2) - generation2;
                Record(caseId, "bytes", allocatedBytes);
                Record($"{caseId}.gc-generation-0", "count", collected0);
                Record($"{caseId}.gc-generation-1", "count", collected1);
                Record($"{caseId}.gc-generation-2", "count", collected2);
                invoke.KeepAlive();
            });

            Console.WriteLine(
                JsonSerializer.Serialize(
                    new
                    {
                        @case = caseId,
                        invocations = 1,
                        warmup = WarmupInvocations,
                    }
                )
            );
            return 0;
        }
        catch (Exception error)
        {
            while (error is TargetInvocationException { InnerException: not null } invocation)
                error = invocation.InnerException;
            Console.Error.WriteLine($"acacia-bench: {error}");
            return 1;
        }
    }

    private static void Record(string caseId, string metric, long value)
    {
        string path = System.Environment.GetEnvironmentVariable("ACACIA_BENCH_OUTPUT")
            ?? throw new InvalidOperationException("ACACIA_BENCH_OUTPUT is required.");
        File.AppendAllText(
            path,
            JsonSerializer.Serialize(
                new
                {
                    @case = caseId,
                    metric,
                    value,
                }
            ) + "\n"
        );
    }

    private static Action[] Hooks<TAttribute>(object instance, MethodInfo benchmark)
        where TAttribute : TargetedAttribute
    {
        return instance
            .GetType()
            .GetMethods(BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance)
            .Where(method => method.GetCustomAttributes<TAttribute>().Any(attribute => attribute.Match(benchmark)))
            .OrderBy(method => method.MetadataToken)
            .Select(method =>
            {
                if (method.GetParameters().Length != 0 || method.ReturnType != typeof(void))
                    throw new InvalidOperationException(
                        $"Benchmark lifecycle method {method.Name} must return void and take no arguments."
                    );
                return method.CreateDelegate<Action>(instance);
            })
            .ToArray();
    }

    private static void InLifecycle(Action[] setup, Action[] cleanup, Action work)
    {
        try
        {
            InvokeHooks(setup);
            work();
        }
        finally
        {
            InvokeHooks(cleanup);
        }
    }

    private static void InvokeHooks(Action[] hooks)
    {
        foreach (Action hook in hooks)
            hook();
    }

    private static IInvocation CreateInvocation(object instance, MethodInfo method)
    {
        Type result = method.ReturnType;
        if (
            method.GetParameters().Length != 0
            || method.ContainsGenericParameters
            || result.IsByRef
            || result.IsByRefLike
            || result.IsPointer
            || typeof(Task).IsAssignableFrom(result)
            || result == typeof(ValueTask)
            || (result.IsGenericType && result.GetGenericTypeDefinition() == typeof(ValueTask<>))
        )
            throw new InvalidOperationException($"Benchmark {method.Name} must be a synchronous parameterless method.");

        if (result == typeof(void))
            return new VoidInvocation(method.CreateDelegate<Action>(instance));

        MethodInfo factory = typeof(FixedWork)
            .GetMethod(nameof(ValueInvocation), BindingFlags.NonPublic | BindingFlags.Static)!
            .MakeGenericMethod(result);
        return (IInvocation)factory.Invoke(null, [instance, method])!;
    }

    private static IInvocation ValueInvocation<TResult>(object instance, MethodInfo method) =>
        new ReturnedInvocation<TResult>(method.CreateDelegate<Func<TResult>>(instance));

    private interface IInvocation
    {
        void Invoke();
        void KeepAlive();
    }

    private sealed class VoidInvocation(Action invoke) : IInvocation
    {
        public void Invoke() => invoke();

        public void KeepAlive() => GC.KeepAlive(invoke);
    }

    private sealed class ReturnedInvocation<TResult>(Func<TResult> invoke) : IInvocation
    {
        private TResult? _result;

        public void Invoke() => _result = invoke();

        public void KeepAlive() => GC.KeepAlive(_result);
    }

    private sealed class Callgrind : IDisposable
    {
        private readonly nint _library;
        private readonly Request _start;
        private readonly Request _stop;

        [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
        private delegate void Request();

        internal Callgrind()
        {
            if (!OperatingSystem.IsLinux())
                throw new PlatformNotSupportedException("Managed Callgrind measurements require Linux.");
            string path = System.Environment.GetEnvironmentVariable("ACACIA_BENCH_CALLGRIND_LIBRARY")
                ?? throw new InvalidOperationException("ACACIA_BENCH_CALLGRIND_LIBRARY is required.");
            if (!Path.IsPathFullyQualified(path))
                throw new ArgumentException("ACACIA_BENCH_CALLGRIND_LIBRARY must be an absolute path.");

            _library = NativeLibrary.Load(path);
            try
            {
                _start = Marshal.GetDelegateForFunctionPointer<Request>(
                    NativeLibrary.GetExport(_library, "acacia_callgrind_start")
                );
                _stop = Marshal.GetDelegateForFunctionPointer<Request>(
                    NativeLibrary.GetExport(_library, "acacia_callgrind_stop")
                );
                // JIT and marshal the stop path before starting any measured work.
                Stop();
            }
            catch
            {
                NativeLibrary.Free(_library);
                throw;
            }
        }

        internal void Start() => _start();

        internal void Stop() => _stop();

        public void Dispose() => NativeLibrary.Free(_library);
    }
}
