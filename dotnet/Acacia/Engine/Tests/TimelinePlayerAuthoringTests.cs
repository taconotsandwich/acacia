using Acacia.Engine.Animation;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A <see cref="TimelinePlayer"/> authored in a scene: the timeline asset reference and
/// <see cref="TimelinePlayer.PlayOnStart"/> live in the woven field storage the scene loader
/// writes, and the binding assignments are the slot-keyed maps the scene stores. The detached
/// script harness serves fixed fields only, so the tests pass the maps to
/// <c>StartWithAssignments</c>, which <see cref="IStart.Start"/> calls with the woven maps.
/// </summary>
public sealed class TimelinePlayerAuthoringTests : IDisposable
{
    private readonly List<string> _errors = new();
    private readonly Node _cube = new(new Entity(0x0000_0001_0000_0101));
    private readonly Node _rig = new(new Entity(0x0000_0001_0000_0102));
    private readonly TimelinePlayer _director = TimelineTestPlayers.Create();
    private readonly AssetRef<NodeAsset> _prop = AssetRef<NodeAsset>.From(AssetId.New());

    public TimelinePlayerAuthoringTests()
    {
        TimelineRegistry.ResetForPlayExit();
        DataBridge.ClearCache();
        TimelinePlayer.SetErrorSinkForTests(_errors.Add);
    }

    public void Dispose()
    {
        TimelinePlayer.SetErrorSinkForTests(null);
        DataBridge.ClearCache();
    }

    [Fact]
    public void SerializedTimelineWithAssignments_PlaysFromSceneData()
    {
        AssetId timelineId = TimelineAuthoredDocuments.Cache(TimelineAuthoredDocuments.FullSchema);
        AssetId introId = TimelineAuthoredDocuments.Cache(TimelineAuthoredDocuments.EditorAuthored);
        TimelinePlayer player = CreateAuthoredPlayer(timelineId);

        StartWithSceneAssignments(player, _cube, AssetRef<TimelineAsset>.From(introId));

        Assert.DoesNotContain(player.StartDiagnostics, IsError);
        Assert.Empty(_errors);
        Assert.Equal(TimelinePlaybackState.Playing, player.State);
        Assert.Same(CachedTimeline(timelineId), player.Timeline);

        TimelineBindingSet bindings = player.Bindings!;
        Assert.True(bindings.TryGetEntity(new("Cube"), out Entity cube));
        Assert.Equal(_cube.Entity, cube);
        Assert.True(bindings.TryGetCameraRig(new("Rig"), out TimelineCameraRigRef rig));
        Assert.Equal(_rig.Entity, rig.Entity);
        Assert.True(bindings.TryGetTimeControl(new("Director"), out ITimelineTimeControl director));
        Assert.Same(_director, director);
        Assert.True(bindings.TryGetAsset(new("Prop"), out AssetRef<NodeAsset> prop));
        Assert.Equal(_prop, prop);
        Assert.True(bindings.TryGetTimeline(new("Intro"), out TimelineDefinition intro));
        Assert.Same(CachedTimeline(introId), intro);
    }

    [Fact]
    public void PlaybackSettings_SurviveStorageRefetchAndDrivePlayback()
    {
        var player = TimelineTestPlayers.Create(LoopMode.Loop, speed: 2f, initialTime: 0.75f, weight: 0.3f);
        ScriptOwnerKey owner = player.PacketOwnerKey;
        ScriptPacketTransport transport = ScriptOwnerCache.For(owner).Transport;
        ScriptOwnerCache.Evict(owner);
        _ = ScriptOwnerCache.For(owner, transport);

        Assert.Equal(LoopMode.Loop, player.LoopMode);
        Assert.Equal(2f, player.Speed);
        Assert.Equal(0.75f, player.InitialTime);
        Assert.Equal(0.3f, player.Weight);
        player.SetTimeline(new TimelineDefinition(TimelineDefinition.SchemaId, 1f, [], []), new TimelineBindingSet());
        player.Play();
        player.Tick(0.25f);
        Assert.Equal(0.25f, player.CurrentTime);
        Assert.Equal(TimelinePlaybackState.Playing, player.State);
        player.Stop();
    }

    [Fact]
    public void APlayerAndItsBindingsTakeALoadedTimelineAsset()
    {
        AssetId id = TimelineAuthoredDocuments.Cache(TimelineAuthoredDocuments.EditorAuthored);
        var asset = Assert.IsType<TimelineAsset>(DataBridge.GetCached(id));
        var slot = new TimelineBindingId("Intro");
        var bindings = new TimelineBindingSet().BindTimeline(slot, asset);
        var player = TimelineTestPlayers.Create();

        player.SetTimeline(asset, bindings);

        Assert.Same(asset.Timeline, player.Timeline);
        Assert.True(bindings.TryGetTimeline(slot, out TimelineDefinition bound));
        Assert.Same(asset.Timeline, bound);
        Assert.Throws<ArgumentException>(() => player.SetTimeline(new TimelineAsset(), bindings));
        Assert.Throws<ArgumentException>(() => bindings.BindTimeline(slot, new TimelineAsset()));
        Assert.Throws<ArgumentNullException>(() => player.SetTimeline((TimelineAsset)null!, bindings));
        Assert.Throws<ArgumentNullException>(() => bindings.BindTimeline(slot, (TimelineAsset)null!));
    }

    [Fact]
    public void MissingRequiredAssignment_ReportsDiagnosticAndDoesNotPlay()
    {
        AssetId timelineId = TimelineAuthoredDocuments.Cache(TimelineAuthoredDocuments.FullSchema);
        AssetId introId = TimelineAuthoredDocuments.Cache(TimelineAuthoredDocuments.EditorAuthored);
        TimelinePlayer player = CreateAuthoredPlayer(timelineId);

        // A scene reference to a node that no longer exists loads as null.
        StartWithSceneAssignments(player, cube: null, AssetRef<TimelineAsset>.From(introId));

        TimelineValidationDiagnostic missing = Assert.Single(player.StartDiagnostics, IsError);
        Assert.Equal("MissingBinding", missing.Code);
        Assert.Equal(new TimelineBindingId("Cube"), missing.BindingId);
        Assert.Contains(missing.Message, Assert.Single(_errors));
        Assert.Equal(TimelinePlaybackState.Stopped, player.State);
    }

    [Fact]
    public void NoAssignments_ReportsEveryRequiredSlot()
    {
        TimelinePlayer player = CreateAuthoredPlayer(
            TimelineAuthoredDocuments.Cache(TimelineAuthoredDocuments.FullSchema)
        );

        player.StartWithAssignments(null, null, null, null);

        TimelineValidationDiagnostic[] errors = player.StartDiagnostics.Where(IsError).ToArray();
        Assert.All(errors, diagnostic => Assert.Equal("MissingBinding", diagnostic.Code));
        Assert.Equal(
            new[] { "Cube", "Rig", "Director", "Prop", "Intro" },
            errors.Select(diagnostic => diagnostic.BindingId?.Value)
        );
        Assert.Equal(errors.Length, _errors.Count);
        Assert.NotNull(player.Timeline);
        Assert.Equal(TimelinePlaybackState.Stopped, player.State);
    }

    [Fact]
    public void CodeAssignedTimeline_WinsOverSerializedAsset()
    {
        AssetId authoredId = TimelineAuthoredDocuments.Cache(TimelineAuthoredDocuments.FullSchema);
        AssetId codeId = TimelineAuthoredDocuments.Cache(TimelineAuthoredDocuments.EditorAuthored);
        TimelineDefinition code = CachedTimeline(codeId);
        TimelinePlayer player = CreateAuthoredPlayer(authoredId);
        player.SetTimeline(code, new TimelineBindingSet().BindEntity(new("Cube"), _cube.Entity));

        ((IStart)player).Start();

        Assert.DoesNotContain(player.StartDiagnostics, IsError);
        Assert.Same(code, player.Timeline);
        Assert.Equal(TimelinePlaybackState.Playing, player.State);
    }

    [Fact]
    public void PlayOnStart_WithoutAnyTimeline_ReportsAndDoesNotPlay()
    {
        TimelinePlayer player = TimelineTestPlayers.Create();
        player.PlayOnStart = true;

        ((IStart)player).Start();

        Assert.Equal("TimelineMissing", Assert.Single(player.StartDiagnostics).Code);
        Assert.Single(_errors);
        Assert.Equal(TimelinePlaybackState.Stopped, player.State);
    }

    private static TimelinePlayer CreateAuthoredPlayer(AssetId timeline)
    {
        TimelinePlayer player = TimelineTestPlayers.Create();
        player.TimelineAssetRef = AssetRef<TimelineAsset>.From(timeline);
        player.PlayOnStart = true;
        Assert.Equal(timeline, player.TimelineAssetRef.Id);
        Assert.True(player.PlayOnStart);
        return player;
    }

    private void StartWithSceneAssignments(TimelinePlayer player, Node? cube, AssetRef<TimelineAsset> intro) =>
        player.StartWithAssignments(
            new Dictionary<string, Node?> { ["Cube"] = cube, ["Rig"] = _rig },
            new Dictionary<string, TimelinePlayer?> { ["Director"] = _director },
            new Dictionary<string, AssetRef<NodeAsset>> { ["Prop"] = _prop },
            new Dictionary<string, AssetRef<TimelineAsset>> { ["Intro"] = intro }
        );

    private static TimelineDefinition CachedTimeline(AssetId id) =>
        Assert.IsType<TimelineAsset>(DataBridge.GetCached(id)).Timeline!;

    private static bool IsError(TimelineValidationDiagnostic diagnostic) =>
        diagnostic.Severity == TimelineDiagnosticSeverity.Error;
}
