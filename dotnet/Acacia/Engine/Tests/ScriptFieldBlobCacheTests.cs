using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Unit coverage for <see cref="AcaciaScript.BlobCacheIsFresh"/>, the pure
/// staleness decision behind the script field-blob cache. The full pointer
/// round-trip and native error paths are exercised by the Rust FFI tests
/// (<c>crates/acacia-scripting-ffi/src/ffi/script/tests.rs</c>); these pin the
/// managed re-fetch policy: a cache is reusable only when it was populated and
/// its captured epoch still equals the world's current structural epoch.
/// </summary>
public class ScriptFieldBlobCacheTests
{
    [Fact]
    public void NeverFetched_IsAlwaysStale()
    {
        // A cache that was never populated must re-fetch regardless of epochs,
        // including the degenerate 0-vs-0 case.
        Assert.False(AcaciaScript.BlobCacheIsFresh(fetched: false, cachedEpoch: 0, currentEpoch: 0));
        Assert.False(AcaciaScript.BlobCacheIsFresh(fetched: false, cachedEpoch: 5, currentEpoch: 5));
    }

    [Fact]
    public void Fetched_MatchingEpoch_IsFresh()
    {
        Assert.True(AcaciaScript.BlobCacheIsFresh(fetched: true, cachedEpoch: 7, currentEpoch: 7));
        // A world that has performed no structural ops sits at epoch 0; a cache
        // fetched against it is still fresh.
        Assert.True(AcaciaScript.BlobCacheIsFresh(fetched: true, cachedEpoch: 0, currentEpoch: 0));
    }

    [Fact]
    public void Fetched_AdvancedEpoch_IsStale()
    {
        // Any structural op advances the world epoch, invalidating the cached
        // pointer and forcing a re-fetch.
        Assert.False(AcaciaScript.BlobCacheIsFresh(fetched: true, cachedEpoch: 7, currentEpoch: 8));
    }

    [Fact]
    public void Fetched_EpochResetToZero_IsStale()
    {
        // A current epoch of 0 while holding a non-zero cached epoch models the
        // off-thread case (acacia_world_structural_epoch returns 0 with no
        // ambient world); the mismatch must force a re-fetch, which then fails
        // cleanly through acacia_script_get_blob_ptr.
        Assert.False(AcaciaScript.BlobCacheIsFresh(fetched: true, cachedEpoch: 3, currentEpoch: 0));
    }
}
