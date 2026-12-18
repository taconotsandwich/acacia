using Acacia.Engine;
using Acacia.Engine.Input;
using Xunit;

namespace Acacia.Testing.Tests;

[Collection("Engine event loop")]
public sealed class InputRecordingTests
{
    private const string Portable =
        """{"frame_delta":0.016666668,"fixed_delta":0.02,"duration_frames":3"""
        + ""","commands":[{"frame":0,"command":{"op":"press","key":"Space"}},"""
        + """{"frame":2,"command":{"op":"release_all"}}]}""";

    [Fact]
    public void PortableRecordingValidatesClocksAndContainsOnlyInput()
    {
        var recording = InputRecording.FromJson(Portable);
        Assert.Equal(3UL, recording.DurationFrames);
        Assert.Equal(0.02f, recording.FixedDelta);
        Assert.Equal(recording.ToJson(), InputRecording.FromJson(recording.ToJson()).ToJson());
        Assert.Throws<ArgumentException>(() => InputRecording.FromJson(Portable.Replace("\"frame\":2", "\"frame\":3")));
        Assert.Throws<ArgumentException>(() =>
            InputRecording.FromJson(Portable.Replace("\"release_all\"", "\"observe\""))
        );
        var context = Context(() => 1, () => (1f / 60, 0.03f));
        Assert.Throws<InvalidOperationException>(() =>
        {
            _ = context.Input.Replay(recording);
        });
        Assert.Empty(context.DrainCommands());
    }

    [Fact]
    public void RecordingAndReplayUseExactOffsetsAndTheFinalApplicationFrame()
    {
        using var loop = new TestEventProbeTests.EngineLoop();
        ulong frame = 10;
        var context = Context(() => frame);
        context.Input.BeginRecord();
        context.Input.Press(Key.Space);
        frame++;
        context.Input.ReleaseAll();
        var recording = context.Input.EndRecord();
        Assert.Equal(2UL, recording.DurationFrames);
        Assert.Equal([0UL, 1UL], recording.Commands.Select(command => command.Frame));
        _ = context.DrainCommands().ToArray();
        Task replay = context.Input.Replay(InputRecording.FromJson(recording.ToJson()));
        Assert.Equal("press", Assert.Single(context.DrainCommands()).GetProperty("op").GetString());
        Assert.Throws<InvalidOperationException>(() =>
        {
            _ = context.Input.Replay(recording);
        });
        Assert.Throws<InvalidOperationException>(() => context.Input.BeginRecord());
        frame++;
        loop.Tick();
        Assert.False(replay.IsCompleted);
        Assert.Equal("release_all", Assert.Single(context.DrainCommands()).GetProperty("op").GetString());
        frame++;
        loop.Tick();
        Assert.True(replay.IsCompletedSuccessfully);
        Assert.Empty(context.DrainCommands());
    }

    [Fact]
    public void ClockChangesFailCaptureAndUnfinishedRecordingFailsNormalCompletion()
    {
        float fixedDelta = 0.02f;
        var context = Context(() => 1, () => (1f / 60, fixedDelta));
        context.Input.BeginRecord();
        context.Input.ReleaseAll();
        fixedDelta = 0.03f;
        context.CaptureEvents();
        fixedDelta = 0.02f;
        Assert.Throws<InvalidOperationException>(() => context.Input.EndRecord());
        var execution = new TestExecution(
            TestExecutionTests.Definition(() =>
                new TestInvocation(
                    test =>
                    {
                        test.Input.BeginRecord();
                        return Task.CompletedTask;
                    },
                    [],
                    []
                )
            ),
            context
        );
        execution.Start();
        Assert.Equal("failed", execution.Status);
        Assert.Contains("unfinished input", Assert.Single(execution.Failures).Message);
    }

    [Fact]
    public void BodyFailureStopsPartialRecordingWithoutHidingTheAssertion()
    {
        var context = Context(() => 1);
        var execution = new TestExecution(
            TestExecutionTests.Definition(() =>
                new TestInvocation(
                    test =>
                    {
                        test.Input.BeginRecord();
                        Expect.Equal(1, 2, "recording body assertion");
                        return Task.CompletedTask;
                    },
                    [],
                    [
                        test =>
                        {
                            test.Input.ReleaseAll();
                            return Task.CompletedTask;
                        },
                    ]
                )
            ),
            context
        );
        execution.Start();
        Assert.Equal("failed", execution.Status);
        Assert.Equal("assertion", Assert.Single(execution.Failures).Kind);
        Assert.Equal("release_all", Assert.Single(context.DrainCommands()).GetProperty("op").GetString());
    }

    [Fact]
    public void CancelingReplayPreventsFutureInputWhileAsyncTeardownAdvances()
    {
        using var loop = new TestEventProbeTests.EngineLoop();
        ulong frame = 1;
        var context = Context(() => frame);
        var execution = new TestExecution(
            TestExecutionTests.Definition(() =>
                new TestInvocation(
                    test => test.Input.Replay(InputRecording.FromJson(Portable)),
                    [],
                    [
                        async test =>
                        {
                            test.Input.ReleaseAll();
                            await test.Wait.Frames(4);
                        },
                    ]
                )
            ),
            context
        );
        execution.Start();
        Assert.Equal("press", Assert.Single(context.DrainCommands()).GetProperty("op").GetString());
        execution.Cancel();
        Assert.Equal("release_all", Assert.Single(context.DrainCommands()).GetProperty("op").GetString());
        for (int index = 0; index < 4; index++)
        {
            frame++;
            loop.Tick();
        }
        Assert.Equal("canceled", execution.Status);
        Assert.Empty(execution.Failures);
        Assert.Empty(context.DrainCommands());
    }

    private static TestContext Context(Func<ulong> frame, Func<(float, float)>? clock = null) =>
        new(
            _ => throw new InvalidOperationException(),
            () => (frame(), frame()),
            runtimeClock: clock ?? (() => (1f / 60, 0.02f))
        );
}
