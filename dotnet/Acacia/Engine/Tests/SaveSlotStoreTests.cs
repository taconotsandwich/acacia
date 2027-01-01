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

        var thumbnail = new SaveThumbnail(1, 2, new byte[] { 1, 2, 3, 4, 5, 6, 7, 8 });
        Task written = Await(
            SaveSystem.WriteAsync(
                "slot_1",
                new SlotSave { level = "forest" },
                new SaveMetadata
                {
                    Custom = { ["chapter"] = "2" },
                    PlaytimeSeconds = 90_000_000.125,
                    Thumbnail = thumbnail,
                },
                TestToken
            )
        );
        Task reading = Run(async () => read = await SaveSystem.ReadAsync<SlotSave>("slot_1", TestToken));
        Task readingOrDefault = Run(async () =>
            readOrDefault = await SaveSystem.ReadOrDefaultAsync<SlotSave>("slot_2", TestToken)
        );
        Task checking = Run(async () => exists = await SaveSystem.ExistsAsync("slot_1", TestToken));
        Task listing = Run(async () => slots = await SaveSystem.ListSlotsAsync(TestToken));
        Assert.False(written.IsCompleted || reading.IsCompleted || checking.IsCompleted || listing.IsCompleted);

        store.FinishFrame();

        Assert.True(written.IsCompletedSuccessfully);
        Assert.True(reading.IsCompletedSuccessfully);
        Assert.True(readingOrDefault.IsCompletedSuccessfully);
        Assert.True(checking.IsCompletedSuccessfully);
        Assert.True(listing.IsCompletedSuccessfully);
        Assert.Equal(("forest", 0), (read?.Data.level, read?.DataVersion));
        Assert.Equal(string.Empty, readOrDefault?.level);
        Assert.True(exists);
        SaveSlotInfo slot = Assert.Single(slots!);
        Assert.Equal(("slot_1", 0), (slot.Name, slot.DataVersion));
        Assert.Equal("2", slot.CustomMetadata["chapter"]);
        Assert.Equal(90_000_000.125, slot.PlaytimeSeconds);
        Assert.Equal((1, 2), (slot.Thumbnail?.Width, slot.Thumbnail?.Height));
        Assert.Equal(thumbnail.Pixels.ToArray(), slot.Thumbnail?.Pixels.ToArray());
    }

    [Fact]
    public void DeleteSlotAsync_FinishesOnceTheSlotIsGone()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        SaveSystem.Write("slot_0", new SlotSave { level = "camp" });

        Task deleted = Await(SaveSystem.DeleteSlotAsync("slot_0", TestToken));
        Assert.False(deleted.IsCompleted);
        store.FinishFrame();

        Assert.True(deleted.IsCompletedSuccessfully);
        Assert.False(SaveSystem.Exists("slot_0"));
    }

    [Fact]
    public void WriteAsync_FaultsWithTheWriteError()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore(refuseWrites: true);

        Task written = Await(SaveSystem.WriteAsync("slot_0", new SlotSave(), null, TestToken));
        store.FinishFrame();

        var error = Assert.IsType<PersistenceException>(written.Exception?.InnerException);
        Assert.Equal(PersistenceError.IO, error.Error);
        Assert.Contains("the fixture backend refuses writes", error.Message);
    }

    [Fact]
    public void ReadAsync_OfABadSlotNameFaults()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();

        Task reading = Run(async () => _ = await SaveSystem.ReadAsync<SlotSave>("Slot 9", TestToken));
        store.FinishFrame();

        var error = Assert.IsType<PersistenceException>(reading.Exception?.InnerException);
        Assert.Equal(PersistenceError.InvalidSlotName, error.Error);
        Assert.Contains("invalid save slot name 'Slot 9'", error.Message);
    }

    [Fact]
    public void Write_PastTheSlotLimitThrowsAndKeepsTheSlotsHeld()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        foreach (string slot in new[] { "a", "b", "c", "d" })
            SaveSystem.Write(slot, new SlotSave { level = slot });

        var error = Assert.Throws<PersistenceException>(() => SaveSystem.Write("e", new SlotSave()));
        Assert.Equal(PersistenceError.SlotLimitReached, error.Error);
        SaveSystem.Write("a", new SlotSave { level = "again" });

        Assert.Contains("the store already keeps its 4 save slots", error.Message);
        Assert.Equal(new[] { "a", "b", "c", "d" }, SaveSystem.ListSlots().Select(slot => slot.Name));
        Assert.Equal("again", SaveSystem.Read<SlotSave>("a")?.Data.level);
    }

    [Fact]
    public void Read_HandsBackTheDataVersionTheSaveWasWrittenAt()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        SaveSystem.Register<VersionedSlotSave>();

        SaveSystem.Write("versioned", new VersionedSlotSave { score = 7 });

        SaveReadResult<VersionedSlotSave>? read = SaveSystem.Read<VersionedSlotSave>("versioned");
        Assert.Equal((7, 2), (read?.Data.score, read?.DataVersion));
        Assert.Equal(2, Assert.Single(SaveSystem.ListSlots()).DataVersion);
    }

    [Fact]
    public void Read_UpgradesASaveFromTheDataVersionItsSlotHolds()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        SaveSystem.Register<HeroV1>();
        SaveSystem.Register<Hero>();
        SaveSystem.Write("hero", new HeroV1 { hp = 30 });

        SaveReadResult<Hero>? read = SaveSystem.Read<Hero>("hero");
        Assert.NotNull(read);
        Assert.Equal((30, 1), (read.Data.health, read.DataVersion));
        Assert.Equal(new[] { "upgrade from 1", "after load" }, read.Data.hooks);

        SaveSystem.Write("hero", read.Data);
        SaveReadResult<Hero>? reread = SaveSystem.Read<Hero>("hero");
        Assert.NotNull(reread);
        Assert.Equal((30, 2), (reread.Data.health, reread.DataVersion));
        Assert.Equal(new[] { "upgrade from 2", "after load" }, reread.Data.hooks);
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
                SaveSystem.Write("slot_1", new SlotSave { level = "cave" });
                existed = SaveSystem.Exists("slot_1");
                readBack = SaveSystem.Read<SlotSave>("slot_1")?.Data.level;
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
        Assert.Equal("cave", SaveSystem.Read<SlotSave>("slot_1")?.Data.level);
        Assert.Null(SaveSystem.Read<SlotSave>("slot_2"));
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
                await SaveSystem.WriteAsync("slot_3", new SlotSave { level = "tower" }, null, token);
                writeResumedOn = Environment.CurrentManagedThreadId;
            });
            reading = Run(async () =>
            {
                readBack = (await SaveSystem.ReadAsync<SlotSave>("slot_3", token))?.Data.level;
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

        var error = Assert.Throws<PersistenceException>(() =>
            SaveSystem.WriteAsync("slot_0", new SlotSave(), null, TestToken)
        );

        Assert.Equal(PersistenceError.Unavailable, error.Error);
        Assert.StartsWith("Failed to start async save slot write", error.Message);
    }

    [Fact]
    public void AsyncMembers_RefuseATokenAlreadyCancelled()
    {
        using var cancelled = new CancellationTokenSource();
        cancelled.Cancel();

        Assert.Throws<OperationCanceledException>(() =>
            SaveSystem.WriteAsync("slot_0", new SlotSave(), null, cancelled.Token)
        );
        Assert.Throws<OperationCanceledException>(() => SaveSystem.ReadAsync<SlotSave>("slot_0", cancelled.Token));
        Assert.Throws<OperationCanceledException>(() =>
            SaveSystem.ReadOrDefaultAsync<SlotSave>("slot_0", cancelled.Token)
        );
        Assert.Throws<OperationCanceledException>(() => SaveSystem.ListSlotsAsync(cancelled.Token));
        Assert.Throws<OperationCanceledException>(() => SaveSystem.ExistsAsync("slot_0", cancelled.Token));
        Assert.Throws<OperationCanceledException>(() => SaveSystem.DeleteSlotAsync("slot_0", cancelled.Token));
        Assert.Throws<ArgumentNullException>(() => SaveSystem.Exists(null!));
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
            await SaveSystem.WriteAsync("slot_2", new SlotSave { level = "keep" }, null, cancel.Token);
            resumed = true;
        });
        cancel.Cancel();
        store.FinishFrame();

        Assert.False(resumed);
        Assert.False(written.IsCompleted);
        Assert.Equal("keep", SaveSystem.Read<SlotSave>("slot_2")?.Data.level);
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
                Slot = "autosave",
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
        Assert.Equal("auto 1", SaveSystem.Read<SlotSave>("autosave")?.Data.level);
        SaveSystem.TickAutoSave(0.5f);
        Assert.Equal(1, made);
        SaveSystem.TickAutoSave(0.5f);
        Assert.Equal(2, made);
    }

    [Fact]
    public void AutoSave_ReportsItsStartThenItsEndOnTheTickAfterTheWriteFinishes()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        var heard = new List<string>();
        SaveSystem.ConfigureAutoSave(LoggedAutoSave("auto", heard, "autosave"));

        SaveSystem.TickAutoSave(1f);
        Assert.Equal(new[] { "auto started", "auto built" }, heard);
        SaveSystem.TickAutoSave(0f);
        Assert.Equal(2, heard.Count);

        store.FinishFrame();
        SaveSystem.TickAutoSave(0.5f);
        Assert.Equal(new[] { "auto started", "auto built", "auto completed" }, heard);
        SaveSystem.TickAutoSave(0.5f);
        store.FinishFrame();
        SaveSystem.TickAutoSave(0f);
        Assert.Equal(new[] { "auto started", "auto built", "auto completed" }, heard.Skip(3));
    }

    [Fact]
    public void AutoSave_ReportsAFactoryThatThrowsAndAWriteThatFails()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        var heard = new List<string>();
        AutoSaveConfig<SlotSave> throwing = LoggedAutoSave("auto", heard, "autosave");
        throwing.DataFactory = () => throw new InvalidDataException("no data");
        SaveSystem.ConfigureAutoSave(throwing);

        var thrown = Assert.Throws<InvalidDataException>(() => SaveSystem.TickAutoSave(1f));
        Assert.Equal(new[] { "auto started", "auto failed: no data" }, heard);
        Assert.Equal("no data", thrown.Message);

        foreach (string slot in new[] { "a", "b", "c", "d" })
            SaveSystem.Write(slot, new SlotSave { level = slot });
        heard.Clear();
        SaveSystem.ConfigureAutoSave(LoggedAutoSave("auto", heard, "e"));
        SaveSystem.TickAutoSave(1f);
        store.FinishFrame();
        SaveSystem.TickAutoSave(0f);

        Assert.Equal(
            new[]
            {
                "auto started",
                "auto built",
                "auto failed: Failed to take save async result: InvalidArgument "
                    + "(the store already keeps its 4 save slots)",
            },
            heard
        );
    }

    [Fact]
    public void AutoSave_ConfiguredAgainHearsNothingOfTheWriteTheLastConfigStarted()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        var heard = new List<string>();
        SaveSystem.ConfigureAutoSave(LoggedAutoSave("first", heard, "autosave"));
        SaveSystem.TickAutoSave(1f);

        SaveSystem.ConfigureAutoSave(LoggedAutoSave("second", heard, "autosave"));
        store.FinishFrame();
        SaveSystem.TickAutoSave(1f);
        store.FinishFrame();
        SaveSystem.TickAutoSave(0f);

        Assert.Equal(
            new[] { "first started", "first built", "second started", "second built", "second completed" },
            heard
        );
    }

    [Fact]
    public void AutoSave_TurnedOffByItsOwnCallbackStaysOff()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        var heard = new List<string>();
        AutoSaveConfig<SlotSave> config = LoggedAutoSave("auto", heard, "autosave");
        config.OnCompleted = () => SaveSystem.ConfigureAutoSave<SlotSave>(null);
        SaveSystem.ConfigureAutoSave(config);

        SaveSystem.TickAutoSave(1f);
        store.FinishFrame();
        SaveSystem.TickAutoSave(1f);
        store.FinishFrame();
        SaveSystem.TickAutoSave(1f);

        Assert.Equal(new[] { "auto started", "auto built" }, heard);
    }

    // An auto-save of slot each second whose callbacks and data factory note in heard what they
    // saw, after name.
    private static AutoSaveConfig<SlotSave> LoggedAutoSave(string name, List<string> heard, string slot) =>
        new()
        {
            Slot = slot,
            IntervalSeconds = 1f,
            DataFactory = () =>
            {
                heard.Add($"{name} built");
                return new SlotSave { level = name };
            },
            OnStarted = () => heard.Add($"{name} started"),
            OnCompleted = () => heard.Add($"{name} completed"),
            OnFailed = error => heard.Add($"{name} failed: {error.Message}"),
        };

    private static CancellationToken TestToken => TestContext.Current.CancellationToken;

    private static Task Run(Func<Task> body) => body();

    private static async Task Await(AcaciaAwaitable awaitable) => await awaitable;

    [Serializable]
    internal sealed class SlotSave
    {
        public string level = string.Empty;
    }

    [Serializable, Version(2)]
    internal sealed class VersionedSlotSave
    {
        public int score;
    }

    // The version-1 hero, which kept its health under hp.
    [Serializable, Version(1)]
    internal sealed class HeroV1
    {
        public int hp;
    }

    // The version-2 hero, which keeps its health under health and notes each hook a read runs.
    [Serializable, Version(2)]
    internal sealed class Hero : IUpgradable, ISerializationCallbacks
    {
        public int health;

        [NonSerialized]
        public List<string> hooks = new();

        void IUpgradable.Upgrade(int fromVersion, StoredFields stored)
        {
            hooks.Add($"upgrade from {fromVersion}");
            if (fromVersion < 2 && stored.TryGet<int>("hp", out int hp))
                health = hp;
        }

        void ISerializationCallbacks.OnAfterLoad() => hooks.Add("after load");
    }
}
