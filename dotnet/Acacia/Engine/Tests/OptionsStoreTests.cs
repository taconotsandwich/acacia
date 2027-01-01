using Acacia.Engine.Persistence;
using Xunit;

namespace Acacia.Engine.Tests;

// Options over a native store that keeps its keys in memory: a save updates the store's cache at
// once, and its awaitable finishes on the script thread once the write reaches the backend.
[Collection("ContinuationScheduler")]
public sealed class OptionsStoreTests : IDisposable
{
    public OptionsStoreTests() => ContinuationScheduler.Clear();

    public void Dispose() => ContinuationScheduler.Clear();

    [Fact]
    public void Get_OfATypeNeverSavedStoresNothing()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();

        UnsavedOptions options = Options.Get<UnsavedOptions>();
        store.Flush();

        Assert.Equal(0.5f, options.brightness);
        Assert.Equal(StatusCode.ComponentNotFound, LoadStatus<UnsavedOptions>());
    }

    [Fact]
    public void Save_ResumesOnTheScriptThreadInTheFrameItsWriteFinishes()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        SavedOptions options = Options.Get<SavedOptions>();
        options.brightness = 0.75f;
        int scriptThread = Environment.CurrentManagedThreadId;
        int? resumedOn = null;

        Task saved = SaveThenResume();
        Assert.Equal(StatusCode.Ok, LoadStatus<SavedOptions>());

        store.Flush();
        ContinuationScheduler.Tick();
        Assert.Null(resumedOn);
        NativeSaveOperation.Tick();
        Assert.Null(resumedOn);
        ContinuationScheduler.Tick();

        Assert.True(saved.IsCompletedSuccessfully);
        Assert.Equal(scriptThread, resumedOn);

        async Task SaveThenResume()
        {
            await Options.Save(options);
            resumedOn = Environment.CurrentManagedThreadId;
        }
    }

    [Fact]
    public void Save_FaultsWithTheWriteErrorAndKeepsTheValue()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore(refuseWrites: true);

        Task saved = Await(Options.Save(new RefusedOptions { brightness = 0.25f }));
        store.FinishFrame();

        var error = Assert.IsType<PersistenceException>(saved.Exception?.InnerException);
        Assert.Equal(PersistenceError.IO, error.Error);
        Assert.Contains("the fixture backend refuses writes", error.Message);
        Assert.Equal(StatusCode.Ok, LoadStatus<RefusedOptions>());
    }

    [Fact]
    public void Reset_AndResetOfOneFieldShowAtOnceAndFinishOnceWritten()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        ResetOptions options = Options.Get<ResetOptions>();
        options.brightness = 0.1f;
        options.quality = "low";
        _ = Options.Save(options);

        Task field = Await(Options.Reset<ResetOptions>("quality"));
        Assert.Equal((0.1f, "high"), (Options.Get<ResetOptions>().brightness, Options.Get<ResetOptions>().quality));
        Task all = Await(Options.Reset<ResetOptions>());
        Assert.Equal((0.5f, "high"), (Options.Get<ResetOptions>().brightness, Options.Get<ResetOptions>().quality));
        Assert.False(field.IsCompleted || all.IsCompleted);

        store.FinishFrame();

        Assert.True(field.IsCompletedSuccessfully);
        Assert.True(all.IsCompletedSuccessfully);
    }

    [Fact]
    public void Get_HandsOutACopyThatOnlySaveStores()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        SavedOptions options = Options.Get<SavedOptions>();
        options.brightness = 0.25f;
        Assert.Equal(0.5f, Options.Get<SavedOptions>().brightness);

        _ = Options.Save(options);
        options.brightness = 0.75f;

        Assert.Equal(0.25f, Options.Get<SavedOptions>().brightness);
        Assert.NotSame(Options.Get<SavedOptions>(), Options.Get<SavedOptions>());
        Assert.Throws<ArgumentNullException>(() => Options.Save<SavedOptions>(null!));
    }

    [Fact]
    public void OnChanged_HearsTheSavesOfAFrameOnceAtTheNextDispatch()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        var heard = new List<float>();
        OptionsChangedHandle handle = Options.OnChanged<SavedOptions>(options =>
        {
            heard.Add(options.brightness);
            options.brightness = 9f;
        });
        OptionsChangedHandle second = Options.OnChanged<SavedOptions>(options => heard.Add(-options.brightness));
        Assert.NotEqual(handle, second);

        _ = Options.Save(new SavedOptions { brightness = 0.25f });
        _ = Options.Save(new SavedOptions { brightness = 0.75f });
        _ = Options.Save(new RefusedOptions());
        Assert.Empty(heard);
        Options.DispatchChanges();
        Options.DispatchChanges();
        Assert.Equal(new[] { 0.75f, -0.75f }, heard);

        Assert.True(Options.RemoveOnChanged(handle));
        Assert.False(Options.RemoveOnChanged(handle));
        _ = Options.Reset<SavedOptions>();
        Options.DispatchChanges();
        Assert.Equal(new[] { 0.75f, -0.75f, -0.5f }, heard);

        Assert.True(Options.RemoveOnChanged(second));
    }

    [Fact]
    public void OnChanged_AHandlerThatThrowsStopsNoOther()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore();
        int heard = 0;
        OptionsChangedHandle failing = Options.OnChanged<SavedOptions>(_ => throw new InvalidDataException("no"));
        OptionsChangedHandle counting = Options.OnChanged<SavedOptions>(_ => heard++);

        _ = Options.Save(new SavedOptions());
        Options.DispatchChanges();

        Assert.Equal(1, heard);
        Assert.True(Options.RemoveOnChanged(failing) && Options.RemoveOnChanged(counting));
    }

    private static async Task Await(AcaciaAwaitable awaitable) => await awaitable;

    private static unsafe StatusCode LoadStatus<T>()
        where T : class, new()
    {
        uint required = 0;
        StatusCode status = NativeMethods.acacia_options_load(Options.TypeId<T>(), IntPtr.Zero, 0, (IntPtr)(&required));
        NativeMethods.acacia_error_clear();
        return status;
    }

    [Serializable, Options]
    internal sealed class UnsavedOptions
    {
        public float brightness = 0.5f;
    }

    [Serializable, Options]
    internal sealed class SavedOptions
    {
        public float brightness = 0.5f;
    }

    [Serializable, Options]
    internal sealed class RefusedOptions
    {
        public float brightness = 0.5f;
    }

    [Serializable, Options]
    internal sealed class ResetOptions
    {
        public float brightness = 0.5f;
        public string quality = "high";
    }
}
