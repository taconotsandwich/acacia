using System.Runtime.ExceptionServices;
using Acacia.Engine;

namespace Acacia.Testing;

public sealed class TestCaseDefinition
{
    public TestCaseDefinition(TestDescriptor descriptor, Func<TestInvocation> create)
    {
        ArgumentNullException.ThrowIfNull(descriptor);
        ArgumentNullException.ThrowIfNull(create);
        ArgumentException.ThrowIfNullOrWhiteSpace(descriptor.Id);
        descriptor.Options.Validate();
        Descriptor = descriptor;
        Create = create;
    }

    public TestDescriptor Descriptor { get; }
    internal Func<TestInvocation> Create { get; }
}

public sealed record TestInvocation(
    Func<TestContext, Task> Body,
    Func<TestContext, Task>[] BeforeEach,
    Func<TestContext, Task>[] AfterEach);

public sealed record TestFailureRecord(
    string Kind,
    string Message,
    string? Expected = null,
    string? Actual = null,
    string? SourceFile = null,
    int SourceLine = 0,
    ulong Frame = 0,
    ulong FixedTick = 0);

public sealed class TestExecution
{
    private readonly TestCaseDefinition _definition;
    private readonly TestContext _context;
    private readonly List<TestFailureRecord> _failures = [];
    private Task? _task;
    private Task? _teardownTask;
    private TestInvocation? _invocation;
    private readonly CancellationTokenSource _continuations = new();
    private bool _canceled;

    public TestExecution(TestCaseDefinition definition, TestContext context)
    {
        _definition = definition;
        _context = context;
    }

    public IReadOnlyList<TestFailureRecord> Failures => _failures;

    public string Status => _canceled
        ? _teardownTask is { IsCompleted: false } ? "running" : "canceled"
        : _task is not { IsCompleted: true }
        ? "running" : _failures.Count > 0 || _task.IsFaulted ? "failed" : "passed";

    // Called in the same native world scope and managed callback guard as gameplay.
    // This starts Tasks; only the production continuation scheduler resumes waits.
    public void Start()
    {
        if (_task is not null)
            throw new InvalidOperationException("The test case has already started.");
        using (ScriptBridge.BeginContinuationScope(_continuations.Token))
            _task = Execute();
        RethrowFatalFailure();
    }

    public void RethrowFatalFailure()
    {
        if (_task?.Exception is { } aggregate)
            ExceptionDispatchInfo.Capture(aggregate.InnerException ?? aggregate).Throw();
        if (_teardownTask?.Exception is { } teardownAggregate)
            ExceptionDispatchInfo.Capture(teardownAggregate.InnerException ?? teardownAggregate).Throw();
    }

    // A body awaiter may disappear without resolving its Task. Teardown is tracked
    // independently and still runs exactly once in the caller's engine scope.
    public void Cancel()
    {
        _canceled = true;
        _continuations.Cancel();
        if (_invocation is not null)
            _ = EnsureTeardown();
        RethrowFatalFailure();
    }

    private async Task Execute()
    {
        TestInvocation invocation;
        try { invocation = _invocation = _definition.Create(); }
        catch (Exception error) when (ScriptBridge.IsDispatchFatal(error)) { throw; }
        catch (Exception error)
        {
            Record("setup", error);
            return;
        }

        bool setupSucceeded = true;
        foreach (Func<TestContext, Task> setup in invocation.BeforeEach)
        {
            if (_canceled) break;
            if (!await Invoke(setup, "setup"))
            {
                setupSucceeded = false;
                break;
            }
        }
        if (setupSucceeded && !_canceled)
            await Invoke(invocation.Body, "script");
        await EnsureTeardown();
    }

    private Task EnsureTeardown()
    {
        if (_teardownTask is not null) return _teardownTask;
        try { _context.Input.Finish(_canceled || _failures.Count > 0); }
        catch (Exception error) { Record("script", error); }
        _context.BeginTeardown();
        _continuations.Cancel();
        using (ScriptBridge.BeginContinuationScope(default))
            return _teardownTask ??= Teardown();
    }

    private async Task Teardown()
    {
        try
        {
            foreach (Func<TestContext, Task> teardown in _invocation!.AfterEach)
                await Invoke(teardown, "teardown");
        }
        finally
        {
            try { _context.Input.Finish(false); }
            catch (Exception error) { Record("teardown", error); }
            _context.StopEventCapture();
        }
    }

    private async Task<bool> Invoke(Func<TestContext, Task> callback, string kind)
    {
        try
        {
            await callback(_context);
            return true;
        }
        catch (Exception error) when (ScriptBridge.IsDispatchFatal(error)) { throw; }
        catch (OperationCanceledException) when (kind != "teardown" && _context.CancellationRequested)
        {
            _canceled = true;
            return false;
        }
        catch (Exception error)
        {
            Record(kind, error);
            return false;
        }
    }

    private void Record(string kind, Exception error)
    {
        // Editor is optional and absent from NativeAOT SDK dependencies.
        if (kind != "teardown" && error.GetType().FullName == "Acacia.Editor.EditorBridgeUnavailableException")
            kind = "capability";
        var assertion = error as TestFailure;
        _failures.Add(new TestFailureRecord(
            kind == "script" && assertion is not null ? "assertion" : kind,
            error.Message,
            assertion?.Expected,
            assertion?.Actual,
            assertion?.SourceFile,
            assertion?.SourceLine ?? 0,
            _context.Frame,
            _context.FixedTick));
    }
}
