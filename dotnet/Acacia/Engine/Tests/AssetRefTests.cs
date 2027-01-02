using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class AssetRefTests
{
    private sealed class TestAsset : Asset { }

    [Fact]
    public void AssetId_Parse_RoundTripsGuid()
    {
        var guid = Guid.Parse("6f9619ff-8b86-d011-b42d-00cf4fc964ff");
        var id = AssetId.Parse(guid.ToString());

        Assert.Equal(guid, id.Value);
        Assert.Equal(guid.ToString(), id.ToString());
    }

    [Fact]
    public void AssetId_TryParse_EmptyString_IsInvalid()
    {
        Assert.False(AssetId.TryParse("", out var id));
        Assert.True(id.IsEmpty);
        Assert.Throws<ArgumentException>(() => AssetId.FromUuid(Guid.Empty));
    }

    [Fact]
    public void AssetRef_Parse_IsStronglyTyped()
    {
        var guid = Guid.Parse("6f9619ff-8b86-d011-b42d-00cf4fc964ff");
        var asset = AssetRef<NodeAsset>.Parse(guid.ToString());

        Assert.Equal(guid, asset.Id.Value);
        Assert.False(asset.IsEmpty);
    }

    [Fact]
    public void Assets_Load_EmptyGenericAssetRef_ReturnsMissingHandle()
    {
        using var handle = Assets.Load<TestAsset>(AssetRef<TestAsset>.Empty);

        Assert.Equal(AssetRef<TestAsset>.Empty, handle.AssetRef);
        Assert.Equal(AssetState.Missing, handle.State);
        Assert.False(handle.IsLoaded);
        Assert.True(handle.IsDone);
        Assert.True(handle.HasFailed);
        Assert.Equal(0f, handle.Progress);
    }

    [Fact]
    public void Assets_Load_EmptyTextureAssetRef_ReturnsMissingHandle()
    {
        using var handle = Assets.Load<TextureAsset>(AssetRef<TextureAsset>.Empty);

        Assert.Equal(AssetRef<TextureAsset>.Empty, handle.AssetRef);
        Assert.Equal(AssetState.Missing, handle.State);
        Assert.True(handle.IsDone);
        Assert.True(handle.HasFailed);
        Assert.Equal("No asset is assigned.", handle.Error);
    }

    [Fact]
    public void AssetServerWrapper_PreservesIdAndHandle()
    {
        var id = AssetId.New();
        var asset = new MeshAsset(id, handle: 42);

        Assert.Equal(typeof(Asset), typeof(MeshAsset).BaseType);
        Assert.Equal(id, asset.Id);
        Assert.Equal(42UL, asset.Handle);
        Assert.Throws<ArgumentException>(() => new MeshAsset(id, handle: 0));
    }

    [Fact]
    public void Assets_Load_UnregisteredAssetRef_ReturnsFailedHandle()
    {
        var id = AssetId.New();

        using var handle = Assets.Load<TestAsset>(AssetRef<TestAsset>.From(id));

        Assert.Equal(AssetRef<TestAsset>.From(id), handle.AssetRef);
        Assert.Equal(AssetState.Failed, handle.State);
        Assert.True(handle.IsDone);
        Assert.True(handle.HasFailed);
        Assert.Equal("No asset loader is registered for this asset type.", handle.Error);
    }

    [Fact]
    public void Assets_ResidentCount_UnregisteredType_Throws()
    {
        // TestAsset has no registered catalog type name, so ResidentCount cannot
        // dispatch and must fail loudly before any FFI crossing.
        Assert.Throws<InvalidOperationException>(() => Assets.ResidentCount<TestAsset>());
    }

    [Fact]
    public void Assets_ResidentCount_ReachesNativeLayer()
    {
        // The FFI symbol must resolve (no EntryPointNotFoundException, proving
        // retention) and the catalog type name must marshal across the boundary.
        // With no global world installed in the test host, the native side reports
        // an error which surfaces as InvalidOperationException -- the realistic
        // boundary other engine APIs hit in unit tests. Either way the call is
        // wired, never a silent success on bad state.
        if (
            !NativeFfiFixture.IsAvailable(
                "assets.resident-count",
                "acacia_asset_resident_count",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return; // Fresh checkout without a built runtime: nothing to probe.

        Assert.Throws<InvalidOperationException>(() => Assets.ResidentCount<MeshAsset>());
    }

    [Fact]
    public void Assets_Load_EmptyNodeAssetRef_ReturnsMissingHandle()
    {
        using var handle = Assets.Load<NodeAsset>(AssetRef<NodeAsset>.Empty);

        Assert.Equal(AssetRef<NodeAsset>.Empty, handle.AssetRef);
        Assert.Equal(AssetState.Missing, handle.State);
        Assert.False(handle.IsLoaded);
        Assert.True(handle.IsDone);
        Assert.True(handle.HasFailed);
        Assert.Equal(0f, handle.Progress);
        Assert.Equal("No asset is assigned.", handle.Error);
    }

    [Fact]
    public async Task AssetHandle_Ready_LoadedHandle_CompletesImmediately()
    {
        var asset = new TestAsset { Id = AssetId.New() };
        using var handle = new AssetHandle<TestAsset>(
            AssetRef<TestAsset>.From(asset.Id),
            handle: 0,
            asset,
            ownsHandle: false,
            state: () => AssetState.Loaded,
            progress: () => 1f
        );
        var awaiter = handle.Ready.GetAwaiter();

        Assert.True(awaiter.IsCompleted);
        Assert.Same(asset, await handle.Ready);
    }

    [Fact]
    public async Task AssetHandle_Ready_FailedHandle_CompletesAndThrows()
    {
        using var handle = new AssetHandle<TestAsset>(AssetRef<TestAsset>.From(Guid.NewGuid()), handle: 0, state: () =>
            AssetState.Failed
        );
        var awaiter = handle.Ready.GetAwaiter();

        Assert.True(handle.IsDone);
        Assert.True(handle.HasFailed);
        Assert.True(awaiter.IsCompleted);
        await Assert.ThrowsAsync<InvalidOperationException>(async () => await handle.Ready);
    }

    [Fact]
    public async Task AssetHandle_Ready_MissingHandle_CompletesAndThrows()
    {
        using var handle = new AssetHandle<TestAsset>(AssetRef<TestAsset>.From(Guid.NewGuid()), handle: 0);
        var awaiter = handle.Ready.GetAwaiter();

        Assert.Equal(AssetState.Missing, handle.State);
        Assert.True(handle.IsDone);
        Assert.True(handle.HasFailed);
        Assert.True(awaiter.IsCompleted);
        await Assert.ThrowsAsync<InvalidOperationException>(async () => await handle.Ready);
    }

    [Fact]
    public void AssetHandle_RejectsInvalidSyntheticStateAndProgress()
    {
        using var badState = new AssetHandle<TestAsset>(
            AssetRef<TestAsset>.From(Guid.NewGuid()),
            handle: 0,
            state: () => (AssetState)255
        );
        Assert.Throws<InvalidOperationException>(() => badState.State);

        using var badProgress = new AssetHandle<TestAsset>(
            AssetRef<TestAsset>.From(Guid.NewGuid()),
            handle: 0,
            progress: () => float.NaN
        );
        Assert.Throws<InvalidOperationException>(() => badProgress.Progress);
    }

    [Fact]
    public void AssetHandle_BytesAndText_ExposePayloadsAndRejectMissingOrDisposed()
    {
        var bytesHandle = new AssetHandle<TestAsset>(
            AssetRef<TestAsset>.From(Guid.NewGuid()),
            handle: 0,
            state: () => AssetState.Loaded,
            bytes: () => [1, 2, 3]
        );
        Assert.Equal(new byte[] { 1, 2, 3 }, bytesHandle.Bytes.ToArray());
        Assert.Throws<InvalidOperationException>(() => bytesHandle.Text);
        bytesHandle.Dispose();
        Assert.Throws<ObjectDisposedException>(() => bytesHandle.Bytes);

        var textHandle = new AssetHandle<TestAsset>(
            AssetRef<TestAsset>.From(Guid.NewGuid()),
            handle: 0,
            state: () => AssetState.Loaded,
            text: () => "hello"
        );
        Assert.Equal("hello", textHandle.Text);
        Assert.Throws<InvalidOperationException>(() => textHandle.Bytes);
        textHandle.Dispose();
        Assert.Throws<ObjectDisposedException>(() => textHandle.Text);
    }

    [Fact]
    public void AssetLoadError_RejectsInvalidShape()
    {
        Assert.Throws<ArgumentException>(() => new AssetLoadError(AssetId.Empty, "message"));
        Assert.Throws<ArgumentNullException>(() => new AssetLoadError(AssetId.New(), null!));
        Assert.Throws<ArgumentException>(() => new AssetLoadError(AssetId.New(), ""));
    }
}
