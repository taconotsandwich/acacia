using System.Numerics;
using Acacia.Engine.Mathematics;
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
                TestDataPayload.Encode(
                    "type = \"InputSettings\"")));

        Assert.Equal(
            -1,
            DataBridge.CacheDataAsset(
                AssetId.New(),
                TestDataPayload.Encode(
                    "type = \"Acacia.Engine.Behavior.BehaviorGraphAsset\"")));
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
        Assert.Throws<ArgumentException>(() => node.AddTag(" "));
        Assert.Throws<ArgumentException>(() => node.RemoveTag(" "));
        Assert.Throws<ArgumentException>(() => node.HasTag(" "));
        Assert.Throws<ArgumentOutOfRangeException>(() => node.Reparent(null, (ReparentMode)99));
        Assert.Throws<ArgumentOutOfRangeException>(() => node.DestroyAfter(TimeSpan.FromMilliseconds(-1)));
        Assert.Throws<InvalidEntityException>(() => node.Name);
        Assert.Throws<InvalidEntityException>(() => node.Enabled);
        Assert.Throws<InvalidEntityException>(() => node.EnabledInTree);
        Assert.Throws<InvalidEntityException>(() => node.RenderLayers);
        Assert.Throws<InvalidEntityException>(() => node.Parent);
        Assert.Throws<InvalidEntityException>(() => node.ChildCount);
        Assert.Throws<ArgumentException>(() => World.Spawn(AssetRef<NodeAsset>.Empty));
        Assert.Throws<ArgumentException>(() => World.SpawnAsync(AssetRef<NodeAsset>.Empty, ct: TestContext.Current.CancellationToken));
        Assert.Throws<ArgumentException>(() => World.CreateNode("", NodeDimension.D3));
        Assert.Throws<ArgumentOutOfRangeException>(() => World.CreateNode((NodeDimension)99));
        var identityPose = new NodePose3D(Vector3.Zero, Quaternion.Identity, Vector3.One);
        Assert.Throws<ArgumentException>(
            () => World.CreateNode(NodeDimension.General, new SpawnOptions { Pose3D = identityPose }));
        Assert.Throws<ArgumentException>(
            () => World.CreateNode("General", NodeDimension.General, new SpawnOptions { Pose3D = identityPose }));
        Assert.Throws<ArgumentException>(
            () => World.CreateNode(NodeDimension.D2, new SpawnOptions { Pose3D = identityPose }));
        Assert.Throws<ArgumentException>(() => World.GetNode(default));
        Assert.Throws<ArgumentException>(() => World.GetNode(NodePath.Self));
        Assert.False(World.TryGetNode(NodeId.Empty, out _));
        Assert.Throws<ArgumentException>(() => World.FindTags(new TagQuery(new[] { "" }, TagQueryMode.Any), ActivityPolicy.Active));
        Assert.Throws<ArgumentNullException>(() => World.FindByName(null!));
        Assert.Throws<ArgumentException>(() => World.FindByName(" "));
        Assert.Throws<ArgumentOutOfRangeException>(() => World.FindByName("Player", (ActivityPolicy)9));
        Node.Destroy(ReadOnlySpan<Node>.Empty);
        Assert.Throws<ArgumentException>(() => Node.Destroy(new Node[] { null! }));
    }

    [Fact]
    public void WorldFindByName_SkipsInactiveNodesByDefault()
    {
        var method = typeof(World).GetMethod(nameof(World.FindByName), new[] { typeof(string), typeof(ActivityPolicy) });
        Assert.NotNull(method);
        var activity = method!.GetParameters()[1];
        Assert.True(activity.HasDefaultValue);
        Assert.Equal(ActivityPolicy.Active, (ActivityPolicy)activity.DefaultValue!);
    }

    [Fact]
    public void EntityAndNodeBulkLifecycleHelpers_AreInternalAndValidateInputs()
    {
        Assert.Null(typeof(EntityRef).GetMethod(
            nameof(EntityRef.GetAliveStates),
            System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Static,
            binder: null,
            new[] { typeof(ReadOnlySpan<EntityRef>), typeof(Span<bool>) },
            modifiers: null));
        Assert.Null(typeof(Node).GetMethod(
            nameof(Node.Destroy),
            System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Static,
            binder: null,
            new[] { typeof(ReadOnlySpan<Node>) },
            modifiers: null));

        EntityRef.GetAliveStates(ReadOnlySpan<EntityRef>.Empty, Span<bool>.Empty);
        Assert.Throws<ArgumentException>(() =>
            EntityRef.GetAliveStates(new EntityRef[1], Span<bool>.Empty));
    }

    [Fact]
    public void Assets_GroupAndCatalogApis_RejectInvalidInputsBeforeNativeCall()
    {
        Assert.Throws<ArgumentNullException>(() => Assets.RegisterDataAssetType<TestAsset>(null!));
        Assert.Throws<ArgumentException>(() => Assets.RegisterDataAssetType<TestAsset>(" "));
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
    public void LayerMask_RejectsInvalidInputsBeforeNativeCall()
    {
        Assert.Throws<ArgumentNullException>(() => PhysicsLayerMask.NameToLayer(null!));
        Assert.Throws<ArgumentException>(() => PhysicsLayerMask.NameToLayer(" "));
        Assert.Throws<ArgumentOutOfRangeException>(() => PhysicsLayerMask.LayerToName(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() => PhysicsLayerMask.LayerToName(32));
        Assert.Throws<ArgumentOutOfRangeException>(() => PhysicsLayerMask.GetMask(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() => PhysicsLayerMask.GetMask(32));
        Assert.Throws<ArgumentNullException>(() => PhysicsLayerMask.GetMask(null!));
        Assert.Throws<ArgumentException>(() => PhysicsLayerMask.GetMask(" "));
    }

    [Fact]
    public void NodePose3D_RejectsNonFiniteAndZeroQuaternion()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new NodePose3D(new Vector3(float.NaN, 0f, 0f), Quaternion.Identity, Vector3.One));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new NodePose3D(Vector3.Zero, new Quaternion(0f, 0f, 0f, float.PositiveInfinity), Vector3.One));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new NodePose3D(Vector3.Zero, default, Vector3.One));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new NodePose3D(Vector3.Zero, Quaternion.Identity, new Vector3(1f, float.NaN, 1f)));
    }

    [Fact]
    public void Bounds3D_RejectsInvalidGeometry()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new Bounds3D(new Vector3(float.NaN, 0f, 0f), Vector3.One));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new Bounds3D(Vector3.Zero, new Vector3(1f, -1f, 1f)));

        var bounds = new Bounds3D(Vector3.Zero, Vector3.One);
        Assert.Throws<ArgumentOutOfRangeException>(() => bounds.Contains(new Vector3(float.NaN, 0f, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => bounds.Expand(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => bounds.Expand(-2f));

        bounds.Extents = new Vector3(float.NaN, 1f, 1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => bounds.Contains(Vector3.Zero));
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
