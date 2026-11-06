// TweenSequence exercises a pure-managed sequencing layer over TweenHandle.
// To avoid the native bridge, these tests swap a fake ITweenLifeProbe onto
// TweenSequenceRunner that drives liveness from an in-memory tick counter.
// End-to-end coverage with a live bridge belongs to the editor harness once
// it lands; the Rust tween FFI suite in
// crates/acacia-tween/tests/integration/ffi.rs does not cover sequencing
// (managed concern).

using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public class TweenSequenceTests : IDisposable
{
    private const float Dt = 1f / 60f;

    private readonly FakeLifeProbe _probe;

    public TweenSequenceTests()
    {
        TweenSequenceRunner.ClearForTesting();
        _probe = new FakeLifeProbe();
        TweenSequenceRunner.LifeProbe = _probe;
    }

    public void Dispose()
    {
        TweenSequenceRunner.ClearForTesting();
        TweenSequenceRunner.ResetLifeProbeForTesting();
    }

    // --- helpers ---

    private static TweenHandle MakeHandle(uint index) => new(index, 1);

    /// <summary>
    /// Fake probe: each registered handle has a "ticks remaining" counter.
    /// Each Tick on the runner decrements the counter for handles still in
    /// the current group (we don't model the group internally; the test just
    /// pumps the runner and asserts how many ticks elapsed before completion).
    /// IsAlive returns true while ticksRemaining > 0; the test decrements via
    /// the StepProbe call inside Tick.
    /// </summary>
    private sealed class FakeLifeProbe : ITweenLifeProbe
    {
        private readonly Dictionary<TweenHandle, int> _alive = new();
        private readonly List<TweenHandle> _killed = new();

        public IReadOnlyList<TweenHandle> KilledHandles => _killed;

        public int LiveCount => _alive.Count;

        public void Configure(TweenHandle handle, int ticksAlive)
        {
            _alive[handle] = ticksAlive;
        }

        public bool IsAlive(TweenHandle handle)
        {
            return _alive.TryGetValue(handle, out var remaining) && remaining > 0;
        }

        public void Kill(TweenHandle handle)
        {
            _killed.Add(handle);
            _alive.Remove(handle);
        }

        /// <summary>Decrement liveness counters for the supplied handles.</summary>
        public void DecrementOne(TweenHandle handle)
        {
            if (!_alive.TryGetValue(handle, out var remaining))
                return;
            remaining--;
            if (remaining <= 0)
                _alive.Remove(handle);
            else
                _alive[handle] = remaining;
        }
    }

    private void Tick(float dt = Dt, params TweenHandle[] decrement)
    {
        // Decrement before the runner sees the state -- the runner observes
        // the "post-frame" liveness, mirroring how the native engine would
        // tick its tween pool before C# polls completion.
        foreach (var h in decrement)
            _probe.DecrementOne(h);
        TweenSequenceRunner.Tick(dt);
    }

    // --- tests ---

    [Fact]
    public async Task Append_Two_RunsSequentially()
    {
        var a = MakeHandle(1);
        var b = MakeHandle(2);
        _probe.Configure(a, 3);
        _probe.Configure(b, 2);

        var task = TweenSequence.Create()
            .Append(a)
            .Append(b)
            .PlayAsync(TestContext.Current.CancellationToken)
            .AsTask();

        // Tick 1: A still alive (3 -> 2), sequence holds.
        Tick(Dt, a);
        Assert.False(task.IsCompleted);

        // Tick 2: A still alive (2 -> 1).
        Tick(Dt, a);
        Assert.False(task.IsCompleted);

        // Tick 3: A dies (1 -> 0). Runner advances to B; B still alive.
        Tick(Dt, a);
        Assert.False(task.IsCompleted);

        // Tick 4: B alive (2 -> 1).
        Tick(Dt, b);
        Assert.False(task.IsCompleted);

        // Tick 5: B dies (1 -> 0). Sequence completes.
        Tick(Dt, b);
        await task;
        Assert.True(task.IsCompletedSuccessfully);
    }

    [Fact]
    public async Task Join_BeginsAtSameTickAsPriorAppend()
    {
        var a = MakeHandle(1);
        var b = MakeHandle(2);
        _probe.Configure(a, 4);
        _probe.Configure(b, 2);

        var task = TweenSequence.Create()
            .Append(a)
            .Join(b)
            .PlayAsync(TestContext.Current.CancellationToken)
            .AsTask();

        // Ticks 1-2: both alive simultaneously.
        Tick(Dt, a, b);
        Assert.True(_probe.IsAlive(a));
        Assert.True(_probe.IsAlive(b));
        Assert.False(task.IsCompleted);

        Tick(Dt, a, b);
        // B has run out (was 2 ticks). A still alive.
        Assert.True(_probe.IsAlive(a));
        Assert.False(_probe.IsAlive(b));
        Assert.False(task.IsCompleted);

        // Ticks 3-4: only A still alive; sequence still waiting on the group.
        Tick(Dt, a);
        Assert.False(task.IsCompleted);

        Tick(Dt, a);
        await task;
        Assert.True(task.IsCompletedSuccessfully);
    }

    [Fact]
    public async Task AppendInterval_Waits()
    {
        var a = MakeHandle(1);
        var b = MakeHandle(2);
        _probe.Configure(a, 1); // dies on the first tick
        _probe.Configure(b, 1);

        var task = TweenSequence.Create()
            .Append(a)
            .AppendInterval(0.5f)
            .Append(b)
            .PlayAsync(TestContext.Current.CancellationToken)
            .AsTask();

        // Tick 1: A dies; runner advances past A's group into the interval.
        Tick(Dt, a);
        Assert.False(task.IsCompleted);

        // Pump 29 more ticks (total 30 * 1/60 = 0.5s). Interval should still
        // be considered "running" until the 30th tick consumes the last bit.
        for (int i = 0; i < 29; i++)
        {
            Tick(Dt);
            // B must not have been polled (still configured alive).
            Assert.True(_probe.IsAlive(b));
        }
        Assert.False(task.IsCompleted);

        // Tick 31: interval has fully elapsed -- runner enters B's group;
        // B is still alive so the sequence holds.
        Tick(Dt);
        Assert.False(task.IsCompleted);

        // Tick 32: B dies, sequence completes.
        Tick(Dt, b);
        await task;
        Assert.True(task.IsCompletedSuccessfully);
    }

    [Fact]
    public async Task Empty_Sequence_Completes_Immediately()
    {
        var vt = TweenSequence.Create().PlayAsync(TestContext.Current.CancellationToken);
        Assert.True(vt.IsCompleted);
        await vt;
    }

    [Fact]
    public async Task Kill_While_Running_Cancels_Awaiter()
    {
        var a = MakeHandle(1);
        var b = MakeHandle(2);
        _probe.Configure(a, 10);
        _probe.Configure(b, 10);

        var seq = TweenSequence.Create()
            .Append(a)
            .Append(b);
        var task = seq.PlayAsync(TestContext.Current.CancellationToken).AsTask();

        Tick(Dt, a);
        Assert.False(task.IsCompleted);

        seq.Kill();
        Assert.Contains(a, _probe.KilledHandles);
        Assert.Contains(b, _probe.KilledHandles);

        // Sequence is observed as ended on the next tick.
        Tick(Dt);
        await task; // Kill (without ct) completes the task successfully.
        Assert.True(task.IsCompletedSuccessfully);
    }

    [Fact]
    public async Task Cancellation_Token_Kills_Sequence()
    {
        var a = MakeHandle(1);
        var b = MakeHandle(2);
        _probe.Configure(a, 10);
        _probe.Configure(b, 10);

        using var cts = new CancellationTokenSource();
        var seq = TweenSequence.Create().Append(a).Append(b);
        var task = seq.PlayAsync(cts.Token).AsTask();

        Tick(Dt, a);
        Assert.False(task.IsCompleted);

        cts.Cancel();

        Assert.Empty(_probe.KilledHandles);

        Tick(Dt);

        Assert.Contains(a, _probe.KilledHandles);
        Assert.Contains(b, _probe.KilledHandles);
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => task);
    }

    [Fact]
    public void PlayExitResetAbandonsWithoutCompletingAwaiterOrRunningCancellation()
    {
        var handle = MakeHandle(1);
        _probe.Configure(handle, 10);

        using var cts = new CancellationTokenSource();
        TweenSequence sequence = TweenSequence.Create().Append(handle);
        Task task = sequence.PlayAsync(cts.Token).AsTask();

        TweenSequenceRunner.ResetForPlayExit();

        Assert.Equal(0, TweenSequenceRunner.ActiveCount);
        Assert.False(task.IsCompleted);
        Assert.Empty(_probe.KilledHandles);

        cts.Cancel();

        Assert.False(task.IsCompleted);
        Assert.Empty(_probe.KilledHandles);

        sequence.Play();
        Assert.Equal(1, TweenSequenceRunner.ActiveCount);
    }

    [Fact]
    public void KillAll_Calls_Kill_On_Each_Handle()
    {
        var a = MakeHandle(1);
        var b = MakeHandle(2);
        var c = MakeHandle(3);
        _probe.Configure(a, 10);
        _probe.Configure(b, 10);
        _probe.Configure(c, 10);

        var seq = TweenSequence.Create()
            .Append(a)
            .Append(b)
            .Append(c);

        seq.Kill();

        Assert.Contains(a, _probe.KilledHandles);
        Assert.Contains(b, _probe.KilledHandles);
        Assert.Contains(c, _probe.KilledHandles);
    }

    [Fact]
    public void Append_After_Play_Throws()
    {
        var a = MakeHandle(1);
        var b = MakeHandle(2);
        _probe.Configure(a, 5);
        _probe.Configure(b, 5);

        var seq = TweenSequence.Create().Append(a);
        seq.Play();

        Assert.Throws<InvalidOperationException>(() => seq.Append(b));
        Assert.Throws<InvalidOperationException>(() => seq.Join(b));
        Assert.Throws<InvalidOperationException>(() => seq.AppendInterval(0.1f));

        // Cleanup -- drive the sequence to completion to avoid leaking state.
        seq.Kill();
        Tick(Dt);
    }

    [Fact]
    public void Mutators_RejectInvalidHandlesAndIntervals()
    {
        var seq = TweenSequence.Create();

        Assert.Throws<ArgumentException>(() => seq.Append(TweenHandle.Invalid));
        Assert.Throws<ArgumentException>(() => seq.Join(TweenHandle.Invalid));
        Assert.Throws<ArgumentOutOfRangeException>(() => seq.AppendInterval(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => seq.AppendInterval(-0.1f));
    }

    [Fact]
    public void Runner_RejectsInvalidDeltaTime()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => TweenSequenceRunner.Tick(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => TweenSequenceRunner.Tick(-0.1f));
    }

    [Fact]
    public void Play_FireAndForget_DeregistersAfterCompletion()
    {
        var a = MakeHandle(1);
        _probe.Configure(a, 1);

        var seq = TweenSequence.Create().Append(a);
        seq.Play();

        Assert.Equal(1, TweenSequenceRunner.ActiveCount);

        _probe.DecrementOne(a);
        TweenSequenceRunner.Tick(Dt);

        Assert.Equal(0, TweenSequenceRunner.ActiveCount);
    }
}
