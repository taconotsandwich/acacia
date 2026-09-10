using System.Runtime.InteropServices;
using System.Text.Json;
using Acacia.Engine;

namespace Acacia.Testing;

public sealed partial class TestDispatcher
{
    public const int InvalidBuffer = -1;
    public const int NoPendingResponse = -2;
    public const int FatalDispatch = -3;

    private readonly Dictionary<string, TestCaseDefinition> _cases;
    private byte[]? _response;
    private TestExecution? _execution;
    private TestContext? _context;
    private CancellationTokenSource? _cancellation;
    private Func<IDisposable>? _editorScope;

    public TestDispatcher(IEnumerable<TestCaseDefinition> cases)
    {
        ArgumentNullException.ThrowIfNull(cases);
        _cases = cases.ToDictionary(item => item.Descriptor.Id, StringComparer.Ordinal);
    }

    // Browser JSExport marshals the complete UTF8 protocol as a string. Both
    // transports execute the same request path and retain the same case state.
    public string DispatchJson(string request)
    {
        _response = null;
        using JsonDocument document = JsonDocument.Parse(request);
        _response = ExecuteRequest(document.RootElement);
        return System.Text.Encoding.UTF8.GetString(_response);
    }

    // UTF8 ABI: a nonempty request executes once and replaces the cached response.
    // Return value >= 0 is the required byte length (no trailing NUL). When capacity
    // is insufficient, nothing is copied. Retry with requestPtr=0, requestLen=0 to
    // copy the cached response; never resubmit the request for a size-probe retry.
    // Cache remains valid after copies until the next nonempty request. Identical
    // nonempty requests are distinct operations, so repeated polls remain useful.
    // Negative return: -1 invalid buffers, -2 no cached response, -3 fatal bridge
    // failure. No managed exception may cross this unmanaged boundary.
    public unsafe int Dispatch(nint requestPtr, int requestLen, nint responsePtr, int responseCapacity)
    {
        if (requestLen < 0 || responseCapacity < 0 ||
            requestLen > 0 && requestPtr == 0 || responseCapacity > 0 && responsePtr == 0)
            return InvalidBuffer;
        try
        {
            if (requestLen > 0)
            {
                _response = null;
                using JsonDocument request = JsonDocument.Parse(new ReadOnlySpan<byte>((void*)requestPtr, requestLen).ToArray());
                _response = ExecuteRequest(request.RootElement);
            }
            if (_response is null)
                return NoPendingResponse;
            if (responseCapacity >= _response.Length)
                Marshal.Copy(_response, 0, responsePtr, _response.Length);
            return _response.Length;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine($"[Acacia.Testing] Managed test dispatch failed: {error}");
            _response = null;
            return FatalDispatch;
        }
    }

    private byte[] ExecuteRequest(JsonElement request)
    {
        string operation = request.GetProperty("op").GetString()
            ?? throw new ArgumentException("A test request requires an operation.");
        if (operation == "discover")
            return WriteDiscovery();
        if (operation == "start")
            _editorScope = CreateEditorScope(request);
        using IDisposable? editorScope = _editorScope?.Invoke();
        bool completed = false;
        Exception? dispatchError = null;
        ScriptBridge.Guard("project test " + operation, 0, () =>
        {
            try
            {
                switch (operation)
                {
                    case "start": Start(request); break;
                    case "cancel":
                        _cancellation?.Cancel();
                        _execution?.Cancel();
                        break;
                    case "poll":
                        _ = request.GetProperty("frame").GetUInt64();
                        _ = request.GetProperty("fixed_tick").GetUInt64();
                        if (_execution is null)
                            throw new InvalidOperationException("No test case is active.");
                        _execution.RethrowFatalFailure();
                        _context?.CaptureEvents();
                        break;
                    default: throw new ArgumentException($"Unknown test operation '{operation}'.");
                }
                completed = true;
            }
            catch (Exception error)
            {
                dispatchError = error;
                throw;
            }
        });
        if (!completed)
            throw new InvalidOperationException("Test dispatch did not complete inside its engine scope.", dispatchError);
        return WriteResult();
    }

    private void Start(JsonElement request)
    {
        if (_execution is not null)
            throw new InvalidOperationException("Each managed test worker executes exactly one case.");
        string id = request.GetProperty("id").GetString() ?? "";
        if (!_cases.TryGetValue(id, out TestCaseDefinition? definition))
            throw new ArgumentException($"Unknown test case '{id}'.");
        var aliases = new Dictionary<string, NodeId>(StringComparer.Ordinal);
        foreach (JsonProperty item in request.GetProperty("fixture_nodes").EnumerateObject())
            aliases.Add(item.Name, NodeId.Parse(item.Value.GetString() ?? ""));
        _cancellation = new CancellationTokenSource();
        var context = new TestContext(
            alias => aliases.TryGetValue(alias, out NodeId nodeId) && World.TryGetNode(nodeId, out Node? node)
                ? node! : throw new TestFailure($"Fixture node '{alias}' is not live or is not registered."),
            // A frame's continuations run before the host's next poll request.
            () => (Time.FrameCount, Time.FixedTickCount),
            _cancellation.Token);
        _context = context;
        _execution = new TestExecution(definition, context);
        _execution.Start();
    }
}
