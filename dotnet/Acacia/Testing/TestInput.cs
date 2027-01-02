using System.Text.Json;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using Acacia.Engine.Input;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW
using Acacia.Engine.Window;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
using Acacia.Engine;
#endif

namespace Acacia.Testing;

public sealed partial class TestInput
{
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW
    /// <summary>The window the keys, text and pointer that follow go to.</summary>
    public WindowId Window { get; set; }

    private ulong TargetWindow => Window.Value;
#else
    private const ulong TargetWindow = 0;
#endif
    private readonly Action<JsonElement> _enqueue;

    internal TestInput(
        Action<JsonElement> enqueue,
        Func<ulong> frame,
        Func<(float FrameDelta, float FixedDelta)> clock,
        TestWait wait,
        Action requireOwningThread
    )
    {
        _enqueue = enqueue;
        _frame = frame;
        _clock = clock;
        _wait = wait;
        _requireOwningThread = requireOwningThread;
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
    public void Press(Key key) => KeyCommand("press", key);

    public void Release(Key key) => KeyCommand("release", key);

    public void PressMouse(MouseButton button) => MouseCommand("press_mouse", button);

    public void ReleaseMouse(MouseButton button) => MouseCommand("release_mouse", button);

    private void KeyCommand(string operation, Key key)
    {
        if (!Enum.IsDefined(key))
            throw new ArgumentOutOfRangeException(nameof(key));
        RecordAndEnqueue(TestCommandJson.Create(operation, ("window", TargetWindow), ("key", key.ToString())));
    }

    private void MouseCommand(string operation, MouseButton button)
    {
        string control = button switch
        {
            MouseButton.Left => "LeftButton",
            MouseButton.Right => "RightButton",
            MouseButton.Middle => "MiddleButton",
            MouseButton.Back => "Button4",
            MouseButton.Forward => "Button5",
            _ => throw new ArgumentOutOfRangeException(nameof(button)),
        };
        RecordAndEnqueue(TestCommandJson.Create(operation, ("window", TargetWindow), ("button", control)));
    }
#endif

    public void TypeText(string text) =>
        RecordAndEnqueue(TestCommandJson.Create("type_text", ("window", TargetWindow), ("text", text)));

    public void MovePointer(float x, float y) =>
        RecordAndEnqueue(TestCommandJson.Create("move_pointer", ("window", TargetWindow), ("x", x), ("y", y)));

    public void Scroll(float x, float y) =>
        RecordAndEnqueue(TestCommandJson.Create("scroll", ("window", TargetWindow), ("x", x), ("y", y)));

    public void ReleaseAll() => RecordAndEnqueue(TestCommandJson.Create("release_all"));

    public void SetGamepadButton(uint device, uint button, bool pressed) =>
        RecordAndEnqueue(
            TestCommandJson.Create("set_gamepad_button", ("device", device), ("button", button), ("pressed", pressed))
        );

    public void SetGamepadAxis(uint device, uint axis, float value)
    {
        if (!float.IsFinite(value) || value < -1 || value > 1)
            throw new ArgumentOutOfRangeException(nameof(value), "Gamepad axes must be between -1 and 1.");
        RecordAndEnqueue(
            TestCommandJson.Create("set_gamepad_axis", ("device", device), ("axis", axis), ("value", value))
        );
    }

    private readonly Func<ulong> _frame;
    private readonly Func<(float FrameDelta, float FixedDelta)> _clock;
    private readonly TestWait _wait;
    private readonly Action _requireOwningThread;
    private RecordingSession? _recording;
    private object? _replay;

    public void BeginRecord()
    {
        _requireOwningThread();
        if (_recording is not null || _replay is not null)
            throw new InvalidOperationException("Finish the active recording or replay before starting another.");
        var clock = _clock();
        InputRecording.ValidateClock(clock);
        _recording = new RecordingSession(_frame(), clock);
    }

    public InputRecording EndRecord()
    {
        _requireOwningThread();
        RecordingSession recording = _recording ?? throw new InvalidOperationException("No input recording is active.");
        _recording = null;
        RequireRecordingClock(recording);
        if (_frame() < recording.Start)
            throw new InvalidOperationException("The recording frame clock moved backwards.");
        ulong duration = Math.Max(1UL, _frame() - recording.Start);
        if (recording.Commands.Count > 0)
            duration = Math.Max(duration, checked(recording.Commands[^1].Frame + 1));
        return new InputRecording(recording.Clock.FrameDelta, recording.Clock.FixedDelta, duration, recording.Commands);
    }

    public Task Replay(InputRecording recording)
    {
        _requireOwningThread();
        ArgumentNullException.ThrowIfNull(recording);
        if (_recording is not null || _replay is not null)
            throw new InvalidOperationException("Finish the active recording or replay before starting another.");
        recording.RequireClock(_clock());
        var owner = new object();
        _replay = owner;
        return ReplayFrames(recording, owner);
    }

    private async Task ReplayFrames(InputRecording recording, object owner)
    {
        try
        {
            ulong start = _frame();
            int next = 0;
            for (ulong offset = 0; offset < recording.DurationFrames; offset++)
            {
                if (!ReferenceEquals(_replay, owner))
                    return;
                recording.RequireClock(_clock());
                if (_frame() != checked(start + offset))
                    throw new InvalidOperationException("Input replay requires consecutive engine frames.");
                while (next < recording.Commands.Count && recording.Commands[next].Frame == offset)
                    _enqueue(recording.Commands[next++].Command);
                await _wait.Frames(1);
            }
            recording.RequireClock(_clock());
            if (_frame() != checked(start + recording.DurationFrames))
                throw new InvalidOperationException("Input replay requires consecutive engine frames.");
        }
        finally
        {
            if (ReferenceEquals(_replay, owner))
                _replay = null;
        }
    }

    internal void Finish(bool canceled)
    {
        bool unfinished = _recording is not null || _replay is not null;
        _recording = null;
        _replay = null;
        if (unfinished && !canceled)
            throw new InvalidOperationException("Test completed with an unfinished input recording or replay.");
    }

    internal void CaptureClock()
    {
        if (_recording is { } recording)
        {
            try
            {
                RequireRecordingClock(recording);
            }
            catch (Exception error)
            {
                recording.ClockFailure ??= error;
            }
        }
    }

    private void RecordAndEnqueue(JsonElement command)
    {
        _requireOwningThread();
        if (_recording is { } recording)
        {
            RequireRecordingClock(recording);
            recording.Commands.Add(new RecordedInput(checked(_frame() - recording.Start), command));
        }
        _enqueue(command);
    }

    private void RequireRecordingClock(RecordingSession recording)
    {
        if (recording.ClockFailure is { } error)
            throw new InvalidOperationException("Input recording clock changed during capture.", error);
        if (_clock() != recording.Clock)
            throw new InvalidOperationException("Input recording clock changed during capture.");
    }

    private sealed class RecordingSession(ulong start, (float FrameDelta, float FixedDelta) clock)
    {
        public ulong Start { get; } = start;
        public (float FrameDelta, float FixedDelta) Clock { get; } = clock;
        public List<RecordedInput> Commands { get; } = [];
        public Exception? ClockFailure { get; set; }
    }
}
