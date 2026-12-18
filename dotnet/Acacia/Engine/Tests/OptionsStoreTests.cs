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
        Options.Get<SavedOptions>().brightness = 0.75f;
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
            await Options.Save<SavedOptions>();
            resumedOn = Environment.CurrentManagedThreadId;
        }
    }

    [Fact]
    public void Save_FaultsWithTheWriteErrorAndKeepsTheValue()
    {
        if (!NativePersistenceStore.IsAvailable)
            return;
        using var store = new NativePersistenceStore(refuseWrites: true);
        Options.Get<RefusedOptions>().brightness = 0.25f;

        Task saved = Await(Options.Save<RefusedOptions>());
        store.FinishFrame();

        var error = Assert.IsType<InvalidOperationException>(saved.Exception?.InnerException);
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
        _ = Options.Save<ResetOptions>();

        Task field = Await(Options.Reset<ResetOptions>("quality"));
        Assert.Equal((0.1f, "high"), (Options.Get<ResetOptions>().brightness, Options.Get<ResetOptions>().quality));
        Task all = Await(Options.Reset<ResetOptions>());
        Assert.Equal((0.5f, "high"), (Options.Get<ResetOptions>().brightness, Options.Get<ResetOptions>().quality));
        Assert.False(field.IsCompleted || all.IsCompleted);

        store.FinishFrame();

        Assert.True(field.IsCompletedSuccessfully);
        Assert.True(all.IsCompletedSuccessfully);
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
