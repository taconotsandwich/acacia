using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;
using Xunit;
using static Acacia.Engine.Behavior.Bt;

namespace Acacia.Engine.Tests;

public class BehaviorApiValidationTests
{
    [Fact]
    public void BlackboardKey_RejectsEmptyNames()
    {
        Assert.Throws<ArgumentException>(() => new BlackboardKey<int>(" "));
        Assert.Throws<ArgumentNullException>(() => new BlackboardKey<int>(null!));
    }

    [Fact]
    public void Blackboard_RejectsTheDefaultKey()
    {
        var blackboard = new Blackboard();
        BlackboardKey<int> unnamed = default;

        Assert.Throws<ArgumentNullException>(() => blackboard.Set(unnamed, 1));
        Assert.Throws<ArgumentNullException>(() => blackboard.TryGet(unnamed, out _));
        Assert.Throws<ArgumentNullException>(() => blackboard.GetOrDefault(unnamed));
        Assert.Throws<ArgumentNullException>(() => blackboard.Has(unnamed));
        Assert.Throws<ArgumentNullException>(() => blackboard.Remove(unnamed));
    }

    [Fact]
    public void FeedbackKind_IsItsNumber()
    {
        var arrived = new FeedbackKind(3);

        Assert.Equal(3u, arrived.Value);
        Assert.Equal(new FeedbackKind(3), arrived);
        Assert.True(arrived == new FeedbackKind(3));
        Assert.True(arrived != new FeedbackKind(4));
        Assert.False(arrived.Equals((object)3u));
        Assert.Equal(new FeedbackKind(3).GetHashCode(), arrived.GetHashCode());
        Assert.Equal("3", arrived.ToString());
    }

    [Fact]
    public void ExecutionId_IsTheIdentityTheRuntimeIssued()
    {
        var first = new ExecutionId(5);

        Assert.Equal(new ExecutionId(5), first);
        Assert.True(first == new ExecutionId(5));
        Assert.True(first != default);
        Assert.False(first.Equals((object)5ul));
        Assert.Equal(new ExecutionId(5).GetHashCode(), first.GetHashCode());
        Assert.Equal("5", first.ToString());
    }

    [Fact]
    public void Blackboard_ReadsAnEntryByItsKeysNameAndType()
    {
        var blackboard = new Blackboard();
        var count = new BlackboardKey<int>("count");
        var sameName = new BlackboardKey<int>("count");
        var otherType = new BlackboardKey<string>("count");

        blackboard.Set(count, 3);

        Assert.Equal("count", count.Name);
        Assert.Equal("count", count.ToString());
        Assert.Equal(1, blackboard.Count);
        Assert.True(blackboard.TryGet(sameName, out int read));
        Assert.Equal(3, read);
        Assert.False(blackboard.TryGet(otherType, out string? text));
        Assert.Null(text);
        Assert.Equal("none", blackboard.GetOrDefault(otherType, "none"));
        Assert.True(blackboard.Has(otherType));
        Assert.True(blackboard.Remove(sameName));
        Assert.False(blackboard.Has(count));
        Assert.False(blackboard.Remove(count));
        Assert.Equal(0, blackboard.GetOrDefault(count));
    }

    [Fact]
    public void LeafTable_RejectsEmptyNamesAndUndefinedKinds()
    {
        var leaves = new LeafTable();

        Assert.Throws<ArgumentException>(() => leaves.Condition(" ", () => true));
        Assert.Throws<ArgumentException>(() => leaves.Task(" ", () => LayerStatus.Success));
        Assert.Throws<ArgumentException>(() => leaves.Action(" ", () => { }));
        Assert.Throws<ArgumentOutOfRangeException>(() => leaves.Contains("Known", (LeafKind)99));
    }

    [Fact]
    public void Descriptors_CopyListsAndRejectInvalidValues()
    {
        string[] enter = { "Enter" };
        var state = new StateDescriptor("Idle", onEnter: enter);
        enter[0] = "Changed";
        Assert.Equal("Enter", state.OnEnter[0]);

        Assert.Throws<ArgumentException>(() => new StateDescriptor(" "));
        Assert.Throws<ArgumentOutOfRangeException>(() => new StateDescriptor("Idle", terminal: (LayerStatus)99));
        Assert.Throws<ArgumentOutOfRangeException>(() => new TransitionDescriptor("Idle", "Run", delay: float.NaN));
        Assert.Throws<ArgumentException>(() =>
            new TransitionDescriptor("Idle", "Run", condition: "Ready", onStatus: LayerStatus.Success)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => new RegionDescriptor("Root", (RegionKind)99));
    }

    [Fact]
    public void GraphBuilderAndBtDsl_RejectMalformedValues()
    {
        Assert.Throws<ArgumentException>(() => new GraphBuilder().Fsm(" ", "Idle"));
        Assert.Throws<ArgumentException>(() =>
        {
            var builder = new GraphBuilder();
            builder.Fsm("Root", "Idle");
            builder.Bt("Root");
        });
        Assert.Throws<ArgumentException>(() => new GraphBuilder().Fsm("Root", "Idle").State("Idle", body: " "));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new GraphBuilder().Fsm("Root", "Idle").Transition("Idle", "Run", delay: float.NaN)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => Wait(float.PositiveInfinity));
        Assert.Throws<ArgumentOutOfRangeException>(() => Parallel((ParallelPolicy)99, Wait(0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => Guard("Ready", Wait(0f), (AbortPolicy)99));
        Assert.Throws<ArgumentOutOfRangeException>(() => Repeat(Wait(0f), 0));
        Assert.Throws<ArgumentException>(() => Task(" "));
    }

    [Fact]
    public void BehaviorGraphDescriptor_RejectsMalformedTopologyAtConstruction()
    {
        Assert.Throws<ArgumentNullException>(() => new BehaviorGraphDescriptor("Root", null!));
        Assert.Throws<ArgumentException>(() =>
            new BehaviorGraphDescriptor(
                "Root",
                new[]
                {
                    new RegionDescriptor(
                        "Root",
                        RegionKind.Fsm,
                        initialState: "Missing",
                        states: new[] { new StateDescriptor("Idle") }
                    ),
                }
            )
        );
    }

    [Fact]
    public void ManagedBehaviorOracle_RejectsInvalidDeltaTimeAndTaskStatus()
    {
        var leaves = new LeafTable();
        leaves.Task("Bad", () => (LayerStatus)99);

        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(Task("Bad"));
        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);

        Assert.Throws<ArgumentOutOfRangeException>(() => runner.Tick(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => runner.Tick(0.016f));
    }

    [Fact]
    public void BehaviorGraphAsset_RejectsInvalidTargetBrainMetadata()
    {
        var asset = new BehaviorGraphAsset();

        Assert.Throws<ArgumentException>(() => asset.TargetBrain = " ");
    }

    [Fact]
    public void BehaviorSnapshot_RejectsInvalidDebugValues()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new BtNodeStatus("Root/0", (BtNodeKind)99, LayerStatus.Running)
        );
        Assert.Throws<ArgumentException>(() => new ActiveDelayTimer("Root", "Idle", " ", 0f, 1f));
        Assert.Throws<ArgumentNullException>(() =>
            new BehaviorSnapshot(
                null,
                null,
                LayerStatus.Running,
                null!,
                Array.Empty<BtNodeStatus>(),
                Array.Empty<ActiveDelayTimer>()
            )
        );
    }

    [Fact]
    public void AgentBrain_RejectsTargetBrainMismatchEvenWhenLeavesMatch()
    {
        var patrolGraph = PatrolBrain.BuildGraph();
        var wrongTarget = new BehaviorGraphAsset(patrolGraph.Descriptor!, targetBrain: typeof(EnemyBrain).FullName);
        var brain = BrainTestHarness.CreateBrain<PatrolBrain>();

        var ex = Assert.Throws<InvalidOperationException>(() => BrainTestHarness.BindAndValidate(brain, wrongTarget));
        Assert.Contains("authored for", ex.Message);
    }

    [Fact]
    public void TheBehaviorRuntimeNamesNothingOfAnimation()
    {
        foreach (
            Type type in typeof(BehaviorTask)
                .Assembly.GetTypes()
                .Where(type => type.Namespace == typeof(BehaviorTask).Namespace)
        )
        {
            foreach (
                Type referenced in new[] { type.BaseType }
                    .Concat(type.GetInterfaces())
                    .Concat(type.GetFields(AllMembers).Select(field => field.FieldType))
                    .Concat(type.GetProperties(AllMembers).Select(property => property.PropertyType))
                    .Concat(type.GetMethods(AllMembers).SelectMany(MethodTypes))
                    .OfType<Type>()
            )
            {
                Assert.False(IsAnimationType(referenced), $"{type} refers to {referenced}");
            }
        }
    }

    private const System.Reflection.BindingFlags AllMembers =
        System.Reflection.BindingFlags.Public
        | System.Reflection.BindingFlags.NonPublic
        | System.Reflection.BindingFlags.Instance
        | System.Reflection.BindingFlags.Static
        | System.Reflection.BindingFlags.DeclaredOnly;

    private static IEnumerable<Type> MethodTypes(System.Reflection.MethodInfo method) =>
        method.GetParameters().Select(parameter => parameter.ParameterType).Append(method.ReturnType);

    private static bool IsAnimationType(Type type) =>
        type.Namespace?.StartsWith("Acacia.Engine.Animation", StringComparison.Ordinal) == true
        || type.GetGenericArguments().Any(IsAnimationType);
}
