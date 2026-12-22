using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using Acacia.Editor;
using Xunit;

namespace Acacia.Testing.Tests;

[Collection("Engine event loop")]
public sealed class TestEditorTransportTests
{
    private static readonly List<string> Requests = [];
    private static readonly byte[] Response = Encoding.UTF8.GetBytes(
        """{"value":null,"error":null,"message":"","refreshHints":[]}"""
    );
    private static int _copies;

    [Fact]
    public async Task CallbackScopesSurviveEngineAwaitsAndRestoreThePreviousBridge()
    {
        Requests.Clear();
        _copies = 0;
        Type scheduler = typeof(Engine.Acacia).Assembly.GetType("Acacia.Engine.ContinuationScheduler")!;
        var tick = scheduler.GetMethod("Tick", BindingFlags.NonPublic | BindingFlags.Static)!.CreateDelegate<Action>();
        var clear = scheduler
            .GetMethod("Clear", BindingFlags.NonPublic | BindingFlags.Static)!
            .CreateDelegate<Action>();
        clear();
        try
        {
            Func<IDisposable> enter = CreateScope();
            Task task;
            using (enter())
            {
                EditorApplication.SaveAll();
                task = SaveOnNextFrame();
                Assert.Throws<EditorBridgeUnavailableException>(() =>
                    Editor.Windows.EditorWindowRegistry.Close("probe-window")
                );
            }
            Assert.False(task.IsCompleted);
            Assert.Throws<EditorBridgeUnavailableException>(() => EditorApplication.SaveAll());
            tick();
            await task;
            Assert.Equal(2, Requests.Count);
            Assert.All(Requests, api => Assert.Equal("Acacia.Editor.Session.Application.SaveAll", api));
            Assert.Equal(2, _copies);
            Assert.Throws<EditorBridgeUnavailableException>(() => EditorApplication.SaveAll());
        }
        finally
        {
            clear();
        }
    }

    [Fact]
    public void MissingEditorCapabilitiesAreClassifiedWithoutAnSdkEditorDependency()
    {
        var execution = new TestExecution(
            TestExecutionTests.Definition(() =>
                new TestInvocation(
                    _ => throw new EditorBridgeUnavailableException(),
                    [],
                    [_ => throw new EditorBridgeUnavailableException("teardown unavailable")]
                )
            ),
            TestExecutionTests.Context()
        );
        execution.Start();
        Assert.Equal("failed", execution.Status);
        Assert.Collection(
            execution.Failures,
            failure => Assert.Equal("capability", failure.Kind),
            failure => Assert.Equal("teardown", failure.Kind)
        );
        Assert.Throws<ArgumentException>(() => ProjectTestEditorHost.CreateScope(0));
    }

    private static unsafe Func<IDisposable> CreateScope() =>
        ProjectTestEditorHost.CreateScope((nint)(delegate* unmanaged[Cdecl]<nint, int, nint, int, int>)&Dispatch);

    private static async Task SaveOnNextFrame()
    {
        await Engine.Acacia.NextFrame();
        EditorApplication.SaveAll();
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static unsafe int Dispatch(nint input, int length, nint output, int capacity)
    {
        if (input != 0)
        {
            using JsonDocument document = JsonDocument.Parse(new ReadOnlySpan<byte>((void*)input, length).ToArray());
            Requests.Add(document.RootElement.GetProperty("api").GetString()!);
            return Response.Length;
        }
        if (capacity < Response.Length)
            return Response.Length;
        Response.CopyTo(new Span<byte>((void*)output, capacity));
        _copies++;
        return Response.Length;
    }
}
