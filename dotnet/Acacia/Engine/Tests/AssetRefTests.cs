using Xunit;

namespace Acacia.Engine.Tests;

public class AssetRefTests
{
    private sealed class TestAsset : Asset
    {
    }

    [Fact]
    public void AssetId_Parse_RoundTripsGuid()
    {
        var guid = Guid.Parse("6f9619ff-8b86-d011-b42d-00cf4fc964ff");
        var id = AssetId.Parse(guid.ToString());

        Assert.Equal(guid, id.Value);
        Assert.Equal(guid.ToString(), id.ToString());
    }

    [Fact]
    public void AssetId_TryParse_EmptyString_ReturnsEmpty()
    {
        Assert.True(AssetId.TryParse("", out var id));
        Assert.True(id.IsEmpty);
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

        Assert.Equal(AssetRef<TestAsset>.Empty, handle.Ref);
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

        Assert.Equal(AssetRef<TextureAsset>.Empty, handle.Ref);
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
    }

    [Fact]
    public void Assets_Load_UnregisteredAssetRef_ReturnsFailedHandle()
    {
        var id = AssetId.New();

        using var handle = Assets.Load<TestAsset>(AssetRef<TestAsset>.From(id));

        Assert.Equal(AssetRef<TestAsset>.From(id), handle.Ref);
        Assert.Equal(AssetState.Failed, handle.State);
        Assert.True(handle.IsDone);
        Assert.True(handle.HasFailed);
        Assert.Equal("No asset loader is registered for this asset type.", handle.Error);
    }

    [Fact]
    public void Assets_Load_EmptyNodeAssetRef_ReturnsManagedLoadedHandle()
    {
        using var handle = Assets.Load<NodeAsset>(AssetRef<NodeAsset>.Empty);

        Assert.Equal(AssetRef<NodeAsset>.Empty, handle.Ref);
        Assert.Equal(AssetState.Loaded, handle.State);
        Assert.True(handle.IsLoaded);
        Assert.True(handle.IsDone);
        Assert.False(handle.HasFailed);
        Assert.Equal(1f, handle.Progress);
        Assert.True(handle.Asset.Ref.IsEmpty);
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
            progress: () => 1f);
        var awaiter = handle.Ready.GetAwaiter();

        Assert.True(awaiter.IsCompleted);
        Assert.Same(asset, await handle.Ready);
    }

    [Fact]
    public async Task AssetHandle_Ready_FailedHandle_CompletesAndThrows()
    {
        using var handle = new AssetHandle<TestAsset>(
            AssetRef<TestAsset>.From(Guid.NewGuid()),
            handle: 0,
            state: () => AssetState.Failed);
        var awaiter = handle.Ready.GetAwaiter();

        Assert.True(handle.IsDone);
        Assert.True(handle.HasFailed);
        Assert.True(awaiter.IsCompleted);
        await Assert.ThrowsAsync<InvalidOperationException>(async () => await handle.Ready);
    }

    [Fact]
    public async Task AssetHandle_Ready_MissingHandle_CompletesAndThrows()
    {
        using var handle = new AssetHandle<TestAsset>(
            AssetRef<TestAsset>.From(Guid.NewGuid()),
            handle: 0);
        var awaiter = handle.Ready.GetAwaiter();

        Assert.Equal(AssetState.Missing, handle.State);
        Assert.True(handle.IsDone);
        Assert.True(handle.HasFailed);
        Assert.True(awaiter.IsCompleted);
        await Assert.ThrowsAsync<InvalidOperationException>(async () => await handle.Ready);
    }
}
