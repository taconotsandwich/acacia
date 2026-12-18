using Acacia.Engine.Persistence;
using Xunit;

namespace Acacia.Engine.Tests;

// Save slots over a native store that keeps its keys in memory: the store's worker runs async
// operations in the order they started, each awaitable finishes on the script thread in the
// frame its operation does, whichever thread awaits it, and the blocking members reach the
// store from any thread.
[Collection("ContinuationScheduler")]
public sealed class SaveSlotStoreTests : IDisposable
{
    public SaveSlotStoreTests()
    {
        ContinuationScheduler.Clear();
        SaveSystem.Register<SlotSave>();
    }

    public void Dispose() => ContinuationScheduler.Clear();

    [Fact]
    public void AsyncMembers_FinishInTheOrderTheyStarted()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        SaveReadResult<SlotSave>? read = null;
        SlotSave? readOrDefault = null;
        bool? exists = null;
        IReadOnlyList<SaveSlotInfo>? slots = null;

        Task written = Await(
            SaveSystem.WriteAsync(
                1,
                new SlotSave { level = "forest" },
                new SaveMetadata { ["chapter"] = "2" },
                TestToken
            )
        );
        Task reading = Run(async () => read = await SaveSystem.ReadAsync<SlotSave>(1, TestToken));
        Task readingOrDefault = Run(async () =>
            readOrDefault = await SaveSystem.ReadOrDefaultAsync<SlotSave>(2, TestToken)
        );
        Task checking = Run(async () => exists = await SaveSystem.ExistsAsync(1, TestToken));
        Task listing = Run(async () => slots = await SaveSystem.ListSlotsAsync(TestToken));
        Assert.False(written.IsCompleted || reading.IsCompleted || checking.IsCompleted || listing.IsCompleted);

        store.FinishFrame();

        Assert.True(written.IsCompletedSuccessfully);
        Assert.True(reading.IsCompletedSuccessfully);
        Assert.True(readingOrDefault.IsCompletedSuccessfully);
        Assert.True(checking.IsCompletedSuccessfully);
        Assert.True(listing.IsCompletedSuccessfully);
        Assert.Equal((true, "forest"), (read?.Exists, read?.Data?.level));
        Assert.Equal(string.Empty, readOrDefault?.level);
        Assert.True(exists);
        SaveSlotInfo slot = Assert.Single(slots!);
        Assert.Equal(1, slot.SlotIndex);
        Assert.Equal("2", slot.CustomMetadata["chapter"]);
    }

    [Fact]
    public void DeleteSlotAsync_FinishesOnceTheSlotIsGone()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        SaveSystem.Write(0, new SlotSave { level = "camp" });

        Task deleted = Await(SaveSystem.DeleteSlotAsync(0, TestToken));
        Assert.False(deleted.IsCompleted);
        store.FinishFrame();

        Assert.True(deleted.IsCompletedSuccessfully);
        Assert.False(SaveSystem.Exists(0));
    }

    [Fact]
    public void WriteAsync_FaultsWithTheWriteError()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore(refuseWrites: true);

        Task written = Await(SaveSystem.WriteAsync(0, new SlotSave(), null, TestToken));
        store.FinishFrame();

        var error = Assert.IsType<InvalidOperationException>(written.Exception?.InnerException);
        Assert.Contains("the fixture backend refuses writes", error.Message);
    }

    [Fact]
    public void ReadAsync_OfASlotPastTheLimitFaults()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();

        Task reading = Run(async () => _ = await SaveSystem.ReadAsync<SlotSave>(9, TestToken));
        store.FinishFrame();

        Assert.IsType<InvalidOperationException>(reading.Exception?.InnerException);
    }

    [Fact]
    public void BlockingMembers_ReachTheStoreFromAThreadWithNoWorld()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        Exception? failure = null;
        bool? existed = null;
        string? readBack = null;

        var worker = new Thread(() =>
        {
            try
            {
                SaveSystem.Write(1, new SlotSave { level = "cave" });
                existed = SaveSystem.Exists(1);
                readBack = SaveSystem.Read<SlotSave>(1).Data?.level;
            }
            catch (Exception ex)
            {
                failure = ex;
            }
        });
        worker.Start();
        worker.Join();

        Assert.Null(failure);
        Assert.Equal((true, "cave"), (existed, readBack));
        Assert.Equal("cave", SaveSystem.Read<SlotSave>(1).Data?.level);
    }

    [Fact]
    public void AsyncMembers_AwaitedOnAThreadWithNoWorld_ResumeOnTheScriptThread()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        CancellationToken token = TestToken;
        int scriptThread = Environment.CurrentManagedThreadId;
        int? writeResumedOn = null;
        int? readResumedOn = null;
        string? readBack = null;
        Task? written = null;
        Task? reading = null;

        var worker = new Thread(() =>
        {
            written = Run(async () =>
            {
                await SaveSystem.WriteAsync(3, new SlotSave { level = "tower" }, null, token);
                writeResumedOn = Environment.CurrentManagedThreadId;
            });
            reading = Run(async () =>
            {
                readBack = (await SaveSystem.ReadAsync<SlotSave>(3, token)).Data?.level;
                readResumedOn = Environment.CurrentManagedThreadId;
            });
        });
        worker.Start();
        worker.Join();
        Assert.False(written!.IsCompleted || reading!.IsCompleted);

        store.FinishFrame();

        Assert.True(written.IsCompletedSuccessfully);
        Assert.True(reading!.IsCompletedSuccessfully);
        Assert.Equal(scriptThread, writeResumedOn);
        Assert.Equal(scriptThread, readResumedOn);
        Assert.Equal("tower", readBack);
    }

    [Fact]
    public void WriteAsync_ThrowsAtTheCallWhenNoStoreRuns()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;

        var error = Assert.Throws<InvalidOperationException>(() =>
            SaveSystem.WriteAsync(0, new SlotSave(), null, TestToken)
        );

        Assert.StartsWith("Failed to start async save slot write", error.Message);
    }

    [Fact]
    public void AsyncMembers_RefuseATokenAlreadyCancelled()
    {
        using var cancelled = new CancellationTokenSource();
        cancelled.Cancel();

        Assert.Throws<OperationCanceledException>(() =>
            SaveSystem.WriteAsync(0, new SlotSave(), null, cancelled.Token)
        );
        Assert.Throws<OperationCanceledException>(() => SaveSystem.ReadAsync<SlotSave>(0, cancelled.Token));
        Assert.Throws<OperationCanceledException>(() => SaveSystem.ReadOrDefaultAsync<SlotSave>(0, cancelled.Token));
        Assert.Throws<OperationCanceledException>(() => SaveSystem.ListSlotsAsync(cancelled.Token));
        Assert.Throws<OperationCanceledException>(() => SaveSystem.ExistsAsync(0, cancelled.Token));
        Assert.Throws<OperationCanceledException>(() => SaveSystem.DeleteSlotAsync(0, cancelled.Token));
    }

    [Fact]
    public void WriteAsync_CancelledWhileItRunsStillWritesAndNeverResumes()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        using var cancel = new CancellationTokenSource();
        bool resumed = false;

        Task written = Run(async () =>
        {
            await SaveSystem.WriteAsync(2, new SlotSave { level = "keep" }, null, cancel.Token);
            resumed = true;
        });
        cancel.Cancel();
        store.FinishFrame();

        Assert.False(resumed);
        Assert.False(written.IsCompleted);
        Assert.Equal("keep", SaveSystem.Read<SlotSave>(2).Data?.level);
    }

    [Fact]
    public void AutoSave_WritesAtItsIntervalAndWaitsForTheWriteInFlight()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        int made = 0;
        SaveSystem.ConfigureAutoSave(
            new AutoSaveConfig<SlotSave>
            {
                SlotIndex = 3,
                IntervalSeconds = 1f,
                DataFactory = () => new SlotSave { level = $"auto {++made}" },
            }
        );

        SaveSystem.TickAutoSave(0.5f);
        Assert.Equal(0, made);
        SaveSystem.TickAutoSave(0.5f);
        Assert.Equal(1, made);
        SaveSystem.TickAutoSave(5f);
        Assert.Equal(1, made);

        store.FinishFrame();
        Assert.Equal("auto 1", SaveSystem.Read<SlotSave>(3).Data?.level);
        SaveSystem.TickAutoSave(0.5f);
        Assert.Equal(1, made);
        SaveSystem.TickAutoSave(0.5f);
        Assert.Equal(2, made);
    }

    private static CancellationToken TestToken => TestContext.Current.CancellationToken;

    private static Task Run(Func<Task> body) => body();

    private static async Task Await(AcaciaAwaitable awaitable) => await awaitable;

    [Serializable]
    internal sealed class SlotSave
    {
        public string level = string.Empty;
    }
}
