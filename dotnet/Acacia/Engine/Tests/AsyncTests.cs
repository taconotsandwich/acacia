using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection("ContinuationScheduler")]
public class AsyncTests : IDisposable
{
    public void Dispose()
    {
        PlayModeRuntime.ResetManagedPlayForTests();
    }

    public AsyncTests()
    {
        ContinuationScheduler.Clear();
        Time.DeltaTime = 0.016f;
    }

    [Fact]
    public void NextFrame_Resumes_After_One_Tick()
    {
        bool resumed = false;

        RunAsync(async () =>
        {
            await global::Acacia.Engine.Acacia.NextFrame();
            resumed = true;
        });

        Assert.False(resumed);
        ContinuationScheduler.Tick();
        Assert.True(resumed);
    }

    [Fact]
    public void Seconds_Resumes_After_Duration()
    {
        bool resumed = false;
        Time.DeltaTime = 0.1f;

        RunAsync(async () =>
        {
            await global::Acacia.Engine.Acacia.Seconds(0.5f);
            resumed = true;
        });

        for (int i = 0; i < 4; i++)
        {
            ContinuationScheduler.Tick();
        }
        Assert.False(resumed);

        ContinuationScheduler.Tick();
        Assert.True(resumed);
    }

    [Fact]
    public void Seconds_Of_Zero_Resumes_In_The_Next_Frame()
    {
        bool resumed = false;

        RunAsync(async () =>
        {
            await global::Acacia.Engine.Acacia.Seconds(0f);
            resumed = true;
        });

        Assert.False(resumed);
        ContinuationScheduler.Tick();
        Assert.True(resumed);
    }

    [Fact]
    public void Seconds_Rejects_Invalid_Durations()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            global::Acacia.Engine.Acacia.Seconds(-0.01f, TestContext.Current.CancellationToken)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            global::Acacia.Engine.Acacia.Seconds(float.NaN, TestContext.Current.CancellationToken)
        );
    }

    [Fact]
    public void Until_Resumes_When_Predicate_True()
    {
        bool condition = false;
        bool resumed = false;

        RunAsync(async () =>
        {
            await global::Acacia.Engine.Acacia.Until(() => condition);
            resumed = true;
        });

        ContinuationScheduler.Tick();
        Assert.False(resumed);

        condition = true;
        ContinuationScheduler.Tick();
        Assert.True(resumed);
    }

    [Fact]
    public void While_Resumes_When_Predicate_Becomes_False()
    {
        bool running = true;
        bool resumed = false;

        RunAsync(async () =>
        {
            await global::Acacia.Engine.Acacia.During(() => running);
            resumed = true;
        });

        ContinuationScheduler.Tick();
        Assert.False(resumed);

        running = false;
        ContinuationScheduler.Tick();
        Assert.True(resumed);
    }

    [Fact]
    public void Predicate_Awaitables_Reject_Null_Predicates()
    {
        Assert.Throws<ArgumentNullException>(() =>
            global::Acacia.Engine.Acacia.Until(null!, TestContext.Current.CancellationToken)
        );
        Assert.Throws<ArgumentNullException>(() =>
            global::Acacia.Engine.Acacia.During(null!, TestContext.Current.CancellationToken)
        );
    }

    [Fact]
    public void Chained_Awaits_Resume_Sequentially()
    {
        int step = 0;

        RunAsync(async () =>
        {
            await global::Acacia.Engine.Acacia.NextFrame();
            step = 1;
            await global::Acacia.Engine.Acacia.NextFrame();
            step = 2;
        });

        Assert.Equal(0, step);
        ContinuationScheduler.Tick();
        Assert.Equal(1, step);
        ContinuationScheduler.Tick();
        Assert.Equal(2, step);
    }

    [Theory]
    [InlineData((int)Phase.FixedUpdate)]
    [InlineData((int)Phase.EndOfFrame)]
    public void A_Phase_Wait_Resumes_Once_In_Each_Tick_Of_Its_Own_Phase(int value)
    {
        var phase = (Phase)value;
        int resumed = 0;
        RunAsync(async () =>
        {
            while (true)
            {
                await (
                    phase == Phase.FixedUpdate
                        ? global::Acacia.Engine.Acacia.NextFixedUpdate()
                        : global::Acacia.Engine.Acacia.EndOfFrame()
                );
                resumed++;
            }
        });

        for (int tick = 1; tick <= 2; tick++)
        {
            foreach (Phase other in Enum.GetValues<Phase>())
            {
                if (other != phase)
                    ContinuationScheduler.Tick(other);
            }
            Assert.Equal(tick - 1, resumed);
            ContinuationScheduler.Tick(phase);
            Assert.Equal(tick, resumed);
        }
    }

    [Theory]
    [InlineData((int)Phase.EarlyUpdate)]
    [InlineData((int)Phase.FixedUpdate)]
    [InlineData((int)Phase.EndOfFrame)]
    public void Clear_And_PurgeEntity_Reach_The_Waits_Of_Every_Phase(int value)
    {
        var phase = (Phase)value;
        const ulong entity = 0x4b01;
        int invoked = 0;
        PendingContinuation Wait(ulong entityBits)
        {
            var pending = new PendingContinuation(() => true, entityBits, phase: phase);
            pending.Register(() => invoked++);
            return pending;
        }

        Assert.False(ContinuationScheduler.HasWaits(phase));
        ContinuationScheduler.Add(Wait(entity));
        Assert.True(ContinuationScheduler.HasWaits(phase));
        ContinuationScheduler.PurgeEntity(entity);
        ContinuationScheduler.Tick(phase);
        Assert.Equal(0, invoked);

        ContinuationScheduler.Add(Wait(0));
        ContinuationScheduler.Clear();
        ContinuationScheduler.Tick(phase);
        Assert.Equal(0, invoked);

        ContinuationScheduler.Add(Wait(entity));
        ContinuationScheduler.Tick(phase);
        Assert.Equal(1, invoked);
        Assert.False(ContinuationScheduler.HasWaits(phase));
    }

    [Fact]
    public void Clear_Removes_All_Pending()
    {
        bool invoked = false;
        var pending = new PendingContinuation(() => true);
        pending.Register(() => invoked = true);
        ContinuationScheduler.Add(pending);

        ContinuationScheduler.Clear();
        ContinuationScheduler.Tick();
        Assert.False(invoked);
    }

    [Fact]
    public void PurgeEntity_RemovesOnlyIndexedContinuations()
    {
        const ulong purgedEntity = 0x4a01;
        int purgedInvocations = 0;
        int survivingInvocations = 0;
        for (int index = 0; index < 1_024; index++)
        {
            ulong entityBits = index % 4 == 0 ? purgedEntity : checked(0x5a00UL + (ulong)index);
            var pending = new PendingContinuation(() => true, entityBits);
            if (entityBits == purgedEntity)
                pending.Register(() => purgedInvocations++);
            else
                pending.Register(() => survivingInvocations++);
            ContinuationScheduler.Add(pending);
        }

        ContinuationScheduler.PurgeEntity(purgedEntity);
        ContinuationScheduler.Tick();

        Assert.Equal(0, purgedInvocations);
        Assert.Equal(768, survivingInvocations);
    }

    [Fact]
    public void Add_From_Other_Threads_Resumes_On_The_Ticking_Thread()
    {
        const int Workers = 4;
        const int PerWorker = 256;
        int tickingThread = Environment.CurrentManagedThreadId;
        int resumed = 0;
        int resumedElsewhere = 0;
        var workers = new Thread[Workers];
        for (int worker = 0; worker < Workers; worker++)
        {
            workers[worker] = new Thread(() =>
            {
                for (int index = 0; index < PerWorker; index++)
                {
                    var pending = new PendingContinuation(() => true);
                    ContinuationScheduler.Add(pending);
                    pending.Register(() =>
                    {
                        resumed++;
                        if (Environment.CurrentManagedThreadId != tickingThread)
                            resumedElsewhere++;
                    });
                }
            });
        }

        foreach (Thread worker in workers)
            worker.Start();
        while (Array.Exists(workers, thread => thread.IsAlive))
            ContinuationScheduler.Tick();
        foreach (Thread worker in workers)
            worker.Join();
        ContinuationScheduler.Tick();

        Assert.Equal(Workers * PerWorker, resumed);
        Assert.Equal(0, resumedElsewhere);
    }

    [Fact]
    public void Register_After_The_Tick_That_Found_It_Ready_Resumes_On_The_Next_Tick()
    {
        int invoked = 0;
        var pending = new PendingContinuation(() => true);
        ContinuationScheduler.Add(pending);
        ContinuationScheduler.Tick();

        pending.Register(() => invoked++);
        Assert.Equal(0, invoked);

        ContinuationScheduler.Tick();
        Assert.Equal(1, invoked);
        ContinuationScheduler.Tick();
        Assert.Equal(1, invoked);
    }

    [Fact]
    public void Runtime_Timing_State_Rejects_Invalid_Internal_Values()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => Time.DeltaTime = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => Time.DeltaTime = -0.01f);
        Assert.Throws<ArgumentOutOfRangeException>(() => Time.FixedDeltaTime = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => new PhaseSignalContinuation((Phase)255));
    }

    [Fact]
    public void DeferredValueAwaitable_Returns_Value_After_Tick()
    {
        int result = 0;
        bool resumed = false;
        var continuation = new DeferredValueContinuation<int>(() => 42);
        ContinuationScheduler.Add(continuation.CreatePending(TestContext.Current.CancellationToken));
        var awaitable = new AcaciaAwaitable<int>(continuation);

        RunAsync(async () =>
        {
            result = await awaitable;
            resumed = true;
        });

        Assert.False(resumed);
        ContinuationScheduler.Tick();
        Assert.True(resumed);
        Assert.Equal(42, result);
    }

    [Fact]
    public void DestroyPurgesContinuationsScheduledByOnDestroy()
    {
        AsyncDestroySchedulingScript.ContinuationRan = false;
        ulong handle = MarshalHelper.Alloc(new AsyncDestroySchedulingScript());
        PlayModeRuntime.TrackGCHandle(handle);

        ScriptBridge.InvokeDestroy(handle, 0xd01);
        ScriptBridge.InvokeEntityDestroyed(0xd01);
        ContinuationScheduler.Tick();

        Assert.False(AsyncDestroySchedulingScript.ContinuationRan);
        Assert.Null(MarshalHelper.GetBehaviour(handle));
        Assert.Null(AcaciaScript.Current);
    }

    [Fact]
    public void PlayExitClearsPendingContinuationsWithoutInvokingThem()
    {
        bool invoked = false;
        var pending = new PendingContinuation(() => true);
        pending.Register(() => invoked = true);
        ContinuationScheduler.Add(pending);

        PlayModeRuntime.InvokeExit();
        ContinuationScheduler.Tick();
        PlayModeRuntime.InvokeExit();

        Assert.False(invoked);
    }

    [Fact]
    public void NormalDestroyDeregistersOwnedHandleBeforeIdempotentPlayExit()
    {
        ulong handle = MarshalHelper.Alloc(new AsyncDestroySchedulingScript());
        PlayModeRuntime.TrackGCHandle(handle);

        ScriptBridge.InvokeDestroy(handle, 0xd02);

        Assert.Equal(0, PlayModeRuntime.ActiveGCHandleCount);
        PlayModeRuntime.InvokeExit();
        PlayModeRuntime.InvokeExit();
        Assert.Null(MarshalHelper.GetBehaviour(handle));
    }

    [Fact]
    public void RepeatedOwnedHandleReleaseDoesNotDoubleFree()
    {
        PlayModeRuntime.InvokeExit();
        ulong handle = MarshalHelper.Alloc(new AsyncDestroySchedulingScript());
        PlayModeRuntime.TrackGCHandle(handle);

        PlayModeRuntime.ReleaseOwnedGCHandle(handle);
        PlayModeRuntime.ReleaseOwnedGCHandle(handle);

        Assert.Equal(0, PlayModeRuntime.ActiveGCHandleCount);
        Assert.Null(MarshalHelper.GetBehaviour(handle));
        PlayModeRuntime.InvokeExit();
    }

    [Fact]
    public void PlayExitFreesRemainingHandleWhenAnotherWasAlreadyReleased()
    {
        PlayModeRuntime.InvokeExit();
        ulong stale = MarshalHelper.Alloc(new AsyncDestroySchedulingScript());
        ulong remaining = MarshalHelper.Alloc(new AsyncDestroySchedulingScript());
        PlayModeRuntime.TrackGCHandle(stale);
        PlayModeRuntime.TrackGCHandle(remaining);
        PlayModeRuntime.ReleaseOwnedGCHandle(stale);

        PlayModeRuntime.InvokeExit();

        Assert.Equal(0, PlayModeRuntime.ActiveGCHandleCount);
        Assert.Null(MarshalHelper.GetBehaviour(remaining));
        PlayModeRuntime.InvokeExit();
    }

    [Fact]
    public unsafe void PlayEnterRollsBackHandlesWhenLaterInputParsingFails()
    {
        const string scriptName = "Acacia.Engine.Tests.PlayEnterRollback";
        ScriptRuntime.ClearManagedScriptFactories();
        ScriptRuntime.RegisterManagedScriptFactory(0xACAC1A01UL, 0xACAC1A02UL, scriptName, 0, static () =>
            new AsyncDestroySchedulingScript()
        );
        typeof(ScriptRuntime)
            .GetField(
                "_fieldMapLoaded",
                System.Reflection.BindingFlags.Static | System.Reflection.BindingFlags.NonPublic
            )!
            .SetValue(null, true);

        byte[] name = System.Text.Encoding.UTF8.GetBytes(scriptName);
        using var stream = new MemoryStream();
        using (var writer = new BinaryWriter(stream, System.Text.Encoding.UTF8, leaveOpen: true))
        {
            writer.Write(1UL);
            writer.Write(checked((ushort)name.Length));
            writer.Write(name);
            writer.Write(0U);
            writer.Write(2UL);
            writer.Write(checked((ushort)name.Length));
            writer.Write(name);
            writer.Write(uint.MaxValue);
        }

        byte[] request = stream.ToArray();
        nint response = 1;
        int responseLength = 1;
        int activeBefore = PlayModeRuntime.ActiveGCHandleCount;
        int allocatedBefore = MarshalHelper.AllocatedCount;
        try
        {
            fixed (byte* requestPtr = request)
            {
                int result = PlayModeRuntime.InvokeEnter(
                    (nint)requestPtr,
                    request.Length,
                    (nint)(&response),
                    (nint)(&responseLength)
                );
                Assert.Equal(-1, result);
            }

            Assert.Equal((nint)0, response);
            Assert.Equal(0, responseLength);
            Assert.Equal(activeBefore, PlayModeRuntime.ActiveGCHandleCount);
            Assert.Equal(allocatedBefore, MarshalHelper.AllocatedCount);
        }
        finally
        {
            ScriptRuntime.ClearManagedScriptFactories();
            ScriptRuntime.ResetFieldMapLoadState();
            PlayModeRuntime.InvokeExit();
        }
    }

    private static void RunAsync(Action asyncAction)
    {
        asyncAction();
    }
}
