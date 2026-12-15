using System.Text.Json;

namespace Acacia.Testing;

public sealed partial class TestInput
{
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
