using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Loader;
using System.Text.Json;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;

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
        if (
            requestLen < 0
            || responseCapacity < 0
            || requestLen > 0 && requestPtr == 0
            || responseCapacity > 0 && responsePtr == 0
        )
            return InvalidBuffer;
        try
        {
            if (requestLen > 0)
            {
                _response = null;
                using JsonDocument request = JsonDocument.Parse(
                    new ReadOnlySpan<byte>((void*)requestPtr, requestLen).ToArray()
                );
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
                    case "start":
                        Start(request);
                        break;
                    case "cancel":
                        _cancellation?.Cancel();
                        _execution?.Cancel();
                        break;
                    case "instances":
                        if (_context is null)
                            throw new InvalidOperationException("No test case is active.");
                        _context.DeliverInstances(request.GetProperty("events"));
                        break;
                    case "poll":
                        _ = request.GetProperty("frame").GetUInt64();
                        _ = request.GetProperty("fixed_tick").GetUInt64();
                        if (_execution is null)
                            throw new InvalidOperationException("No test case is active.");
                        _execution.RethrowFatalFailure();
                        _context?.CaptureEvents();
                        break;
                    default:
                        throw new ArgumentException($"Unknown test operation '{operation}'.");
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
            throw new InvalidOperationException(
                "Test dispatch did not complete inside its engine scope.",
                dispatchError
            );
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
            alias =>
                aliases.TryGetValue(alias, out NodeId nodeId) && World.TryGetNode(nodeId, out Node? node)
                    ? node!
                    : throw new TestFailure($"Fixture node '{alias}' is not live or is not registered."),
            // A frame's continuations run before the host's next poll request.
            () => (Time.FrameCount, Time.FixedTickCount),
            _cancellation.Token
        );
        _context = context;
        _execution = new TestExecution(definition, context);
        _execution.Start();
    }

    private static Func<IDisposable>? CreateEditorScope(JsonElement request)
    {
        if (
            !request.TryGetProperty("editor_callback", out JsonElement pointer)
            || pointer.ValueKind == JsonValueKind.Null
        )
            return null;
#if ACACIA_EDITOR
        nint callback = checked((nint)pointer.GetUInt64());
        AssemblyLoadContext context = AssemblyLoadContext.GetLoadContext(typeof(TestDispatcher).Assembly)
            ?? throw new InvalidOperationException("The project test assembly has no load context.");
        Assembly editor = context.LoadFromAssemblyName(new AssemblyName("Acacia.Editor"));
        Type host = editor.GetType("Acacia.Editor.ProjectTestEditorHost", throwOnError: true)!;
        MethodInfo create = host.GetMethod("CreateScope", BindingFlags.Public | BindingFlags.Static)
            ?? throw new InvalidOperationException("The loaded editor assembly has no project test transport.");
        return create.CreateDelegate<Func<nint, Func<IDisposable>>>()(callback);
#else
        throw new NotSupportedException("Editor transport capability requires an editor test build.");
#endif
    }

    private byte[] WriteDiscovery() =>
        WriteJson(writer =>
        {
            writer.WriteStartObject();
            writer.WriteStartArray("tests");
            foreach (
                TestCaseDefinition definition in _cases.Values.OrderBy(
                    item => item.Descriptor.Id,
                    StringComparer.Ordinal
                )
            )
            {
                TestDescriptor descriptor = definition.Descriptor;
                writer.WriteStartObject();
                writer.WriteString("id", descriptor.Id);
                writer.WriteString("name", descriptor.Name);
                writer.WriteString("language", "csharp");
                WriteSource(writer, descriptor.SourceFile, descriptor.SourceLine);
                WriteOptions(writer, descriptor.Options);
                WriteStrings(writer, "covers", descriptor.Covers);
                writer.WriteStartArray("parameters");
                foreach (object? parameter in descriptor.Parameters)
                    TestCommandJson.WriteValue(writer, parameter, nonFiniteAsNames: true);
                writer.WriteEndArray();
                writer.WriteEndObject();
            }
            writer.WriteEndArray();
            writer.WriteEndObject();
        });

    private byte[] WriteResult() =>
        WriteJson(writer =>
        {
            writer.WriteStartObject();
            writer.WriteString("status", _execution?.Status ?? "canceled");
            if (_execution?.Failures.FirstOrDefault() is { } failure)
            {
                writer.WritePropertyName("failure");
                WriteFailure(writer, failure);
            }
            else
                writer.WriteNull("failure");
            writer.WriteStartArray("failures");
            if (_execution is not null)
                foreach (TestFailureRecord item in _execution.Failures)
                    WriteFailure(writer, item);
            writer.WriteEndArray();
            writer.WriteStartArray("commands");
            if (_context is not null)
                foreach (JsonElement command in _context.DrainCommands())
                    command.WriteTo(writer);
            writer.WriteEndArray();
            writer.WriteStartArray("observations");
            writer.WriteEndArray();
            writer.WriteEndObject();
        });

    private static void WriteFailure(Utf8JsonWriter writer, TestFailureRecord failure)
    {
        writer.WriteStartObject();
        writer.WriteString("kind", failure.Kind);
        writer.WriteString("message", failure.Message);
        writer.WriteString("expected", failure.Expected);
        writer.WriteString("actual", failure.Actual);
        WriteSource(writer, failure.SourceFile, failure.SourceLine);
        writer.WriteNumber("frame", failure.Frame);
        writer.WriteNumber("fixed_tick", failure.FixedTick);
        writer.WriteEndObject();
    }

    private static void WriteOptions(Utf8JsonWriter writer, TestOptions options)
    {
        writer.WriteStartObject("options");
        writer.WriteString("fixture", options.Fixture);
        writer.WriteString("host", options.Host.ToString().ToLowerInvariant());
        writer.WriteString("plan", options.Plan);
        writer.WriteString("instance", options.Instance);
        writer.WriteString("presentation", options.Presentation.ToString().ToLowerInvariant());
        WriteStrings(writer, "requires", options.Requires);
        WriteStrings(writer, "tags", options.Tags);
        writer.WriteNumber("frame_delta", options.FrameDelta);
        if (options.FixedDelta is { } fixedDelta)
            writer.WriteNumber("fixed_delta", fixedDelta);
        else
            writer.WriteNull("fixed_delta");
        writer.WriteNumber("max_frames", options.MaxFrames);
        writer.WriteNumber("timeout_milliseconds", options.TimeoutMilliseconds);
        writer.WriteNumber("max_instances", options.MaxInstances);
        writer.WriteEndObject();
    }

    private static void WriteSource(Utf8JsonWriter writer, string? file, int line)
    {
        if (string.IsNullOrEmpty(file))
        {
            writer.WriteNull("source");
            return;
        }
        writer.WriteStartObject("source");
        writer.WriteString("file", file);
        writer.WriteNumber("line", line);
        writer.WriteEndObject();
    }

    private static void WriteStrings(Utf8JsonWriter writer, string name, IEnumerable<string> values)
    {
        writer.WriteStartArray(name);
        foreach (string value in values)
            writer.WriteStringValue(value);
        writer.WriteEndArray();
    }

    private static byte[] WriteJson(Action<Utf8JsonWriter> write)
    {
        using var output = new MemoryStream();
        using (var writer = new Utf8JsonWriter(output))
            write(writer);
        return output.ToArray();
    }
}
