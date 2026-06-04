using System.Numerics;
using Xunit;

namespace Acacia.Engine.Tests;

public class RuntimeReferenceApiValidationTests
{
    private sealed class TestAsset : Asset
    {
    }

    private sealed class TestComponent : Component
    {
    }

    [Fact]
    public void AssetIdParsing_RejectsImplicitEmptyAndCompatibilityTokens()
    {
        Assert.False(AssetId.TryParse("", out _));
        Assert.False(AssetId.TryParse(" ", out _));
        Assert.False(AssetId.TryParse("AssetId.Empty", out _));
        Assert.False(AssetId.TryParse(Guid.Empty.ToString(), out _));
        Assert.Throws<FormatException>(() => AssetId.Parse(""));
        Assert.Throws<FormatException>(() => AssetId.Parse("AssetId.Empty"));
        Assert.Throws<ArgumentException>(() => AssetId.FromStableName(" "));
    }

    [Fact]
    public void AssetRefParsing_RejectsImplicitEmpty()
    {
        Assert.False(AssetRef<NodeAsset>.TryParse("", out var emptyText));
        Assert.Equal(AssetRef<NodeAsset>.Empty, emptyText);
        Assert.False(AssetRef<NodeAsset>.TryParse("AssetId.Empty", out _));
        Assert.Throws<FormatException>(() => AssetRef<NodeAsset>.Parse(""));
    }

    [Fact]
    public void DataBridge_RejectsLegacyIdAndBehaviorGraphTypeAliases()
    {
        DataBridge.ClearCache();

        Assert.Throws<FormatException>(() =>
            DataBridge.CacheDataAsset(
                "legacy/settings-name",
                "type = \"InputSettings\"\ndefault_scheme = \"Gamepad\""));

        Assert.Equal(
            -1,
            DataBridge.CacheDataAsset(
                AssetId.New(),
                "type = \"Acacia.Engine.Behavior.BehaviorGraphAsset\""));
    }

    [Fact]
    public void NodePath_RejectsDefaultEmptyAndMalformedPaths()
    {
        Assert.Throws<ArgumentNullException>(() => new NodePath(null!));
        Assert.Throws<ArgumentException>(() => new NodePath(""));
        Assert.Throws<ArgumentException>(() => new NodePath(" "));
        Assert.Throws<ArgumentException>(() => new NodePath("/Root"));
        Assert.Throws<ArgumentException>(() => new NodePath("Root/"));
        Assert.Throws<ArgumentException>(() => new NodePath("Root//Child"));
        Assert.Throws<ArgumentException>(() => new NodePath("Root/./Child"));

        var valid = new NodePath("Root/Child");
        Assert.Equal("Root/Child", valid.Value);
        Assert.True(NodePath.Self.IsSelf);
    }

    [Fact]
    public void NodeAndWorldApis_RejectInvalidValuesBeforeNativeLookup()
    {
        var node = new Node(default);

        Assert.Throws<ArgumentException>(() => node.Name = " ");
        Assert.Throws<ArgumentException>(() => node.GetNode(default));
        Assert.Throws<ArgumentException>(() => node.AddToGroup(" "));
        Assert.Throws<ArgumentException>(() => node.RemoveFromGroup(" "));
        Assert.Throws<ArgumentException>(() => node.IsInGroup(" "));
        Assert.Throws<ArgumentOutOfRangeException>(() => node.Reparent(null, (ReparentMode)99));
        Assert.Throws<ArgumentOutOfRangeException>(() => node.DestroyAfter(TimeSpan.FromMilliseconds(-1)));
        Assert.Throws<ArgumentException>(() => World.GetNode(default));
        Assert.Throws<ArgumentException>(() => World.GetNode(NodePath.Self));
        Assert.False(World.TryGetNode(NodeId.Empty, out _));
        Assert.Throws<ArgumentException>(() => World.GetNodesInGroup(""));
    }

    [Fact]
    public void Assets_GroupAndCatalogApis_RejectInvalidInputsBeforeNativeCall()
    {
        Assert.Throws<ArgumentException>(() => Assets.GetCatalogType(AssetId.Empty));
        Assert.Throws<ArgumentException>(() => Assets.GetPath(AssetId.Empty));
        Assert.Throws<ArgumentException>(() => Assets.GetDependencies(AssetId.Empty));
        Assert.Throws<ArgumentException>(() => Assets.GetDependents(AssetId.Empty));
        Assert.Throws<ArgumentException>(() => Assets.Reload(AssetRef<TestAsset>.Empty, ReadOnlySpan<byte>.Empty));
        Assert.Throws<ArgumentException>(() => Assets.LoadLabel(" "));
        Assert.Throws<ArgumentException>(() => Assets.PreloadLabel(""));
        Assert.Throws<ArgumentException>(() => Assets.UnloadLabel(" "));
        Assert.Throws<ArgumentNullException>(() => Assets.AddCatalog(null!));
        Assert.Throws<ArgumentException>(() => Assets.AddCatalog(Array.Empty<byte>()));
    }

    [Fact]
    public void NodePose_RejectsNonFiniteAndZeroQuaternion()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new NodePose(new Vector3(float.NaN, 0f, 0f), Quaternion.Identity, Vector3.One));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new NodePose(Vector3.Zero, new Quaternion(0f, 0f, 0f, float.PositiveInfinity), Vector3.One));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new NodePose(Vector3.Zero, default, Vector3.One));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new NodePose(Vector3.Zero, Quaternion.Identity, new Vector3(1f, float.NaN, 1f)));
    }

    [Fact]
    public void HandlesAndComponents_RejectDisposedOrInvalidIdentity()
    {
        var asset = new TestAsset { Id = AssetId.New() };
        using var handle = new AssetHandle<TestAsset>(
            AssetRef<TestAsset>.From(asset.Id),
            handle: 0,
            asset,
            ownsHandle: false,
            state: () => AssetState.Loaded,
            progress: () => 1f);

        handle.Dispose();
        Assert.Throws<ObjectDisposedException>(() => handle.State);
        Assert.Throws<ObjectDisposedException>(() => handle.Progress);
        Assert.Throws<ObjectDisposedException>(() => handle.Error);
        Assert.Throws<ObjectDisposedException>(() => handle.Asset);
        Assert.Throws<ObjectDisposedException>(() => handle.Ready);

        Assert.Throws<ArgumentException>(() => new AssetGroupHandle(0));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            NativeComponentCache.GetOrCreate(default, (ManagedComponentKind)999, () => null));
        Assert.Throws<ArgumentNullException>(() =>
            NativeComponentCache.GetOrCreate(default, ManagedComponentKind.Transform3D, null!));

        var component = new TestComponent();
        Assert.False(component.IsAlive);
        Assert.Throws<InvalidEntityException>(() => component.Node);
    }
}
