#nullable enable
using Acacia.Engine.Persistence;

namespace Acacia.Engine.Tests;

/// <summary>
/// A native world for one test on this thread, whose store keeps its keys in memory and is also
/// the store threads with no world reach, as the runtime's is. The exports come from the runtime's
/// <c>test-fixtures</c> build.
/// </summary>
internal sealed class NativePersistenceStore : IDisposable
{
    internal static readonly string[] Exports =
    [
        "acacia_test_persistence_world_install",
        "acacia_test_persistence_flush",
        "acacia_test_persistence_world_uninstall",
    ];

    private readonly ulong _world;

    /// <param name="refuseWrites">Whether every write and delete the store runs fails.</param>
    internal NativePersistenceStore(bool refuseWrites = false)
    {
        _world = NativeTestFixtures.acacia_test_persistence_world_install(refuseWrites ? (byte)1 : (byte)0);
        if (_world == 0)
            throw new InvalidOperationException(NativeErrors.Describe("The fixture store did not install."));
    }

    internal static bool IsAvailable => NativeFfiFixture.IsAvailable("persistence store", Exports);

    /// <summary>Wait until the store's worker has run every operation started so far.</summary>
    internal void Flush()
    {
        if (NativeTestFixtures.acacia_test_persistence_flush() == 0)
            throw new InvalidOperationException(NativeErrors.Describe("The fixture store did not flush."));
    }

    /// <summary>
    /// Flush, then run the part of a frame that finishes persistence operations and resumes the code
    /// awaiting them.
    /// </summary>
    internal void FinishFrame()
    {
        Flush();
        NativeSaveOperation.Tick();
        ContinuationScheduler.Tick();
    }

    public void Dispose()
    {
        SaveSystem.ResetForPlayExit();
        if (NativeTestFixtures.acacia_test_persistence_world_uninstall(_world) == 0)
            throw new InvalidOperationException(NativeErrors.Describe("The fixture store did not uninstall."));
    }
}
