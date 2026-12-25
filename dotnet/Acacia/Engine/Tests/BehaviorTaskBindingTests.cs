#nullable enable

using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;
using Xunit;
using static Acacia.Engine.Behavior.Bt;

namespace Acacia.Engine.Tests;

/// <summary>Binding a graph refuses every bad task node before anything runs, and says which.</summary>
public class BehaviorTaskBindingTests
{
    private sealed class BindingOwner { }

    private static BehaviorGraphAsset Asset(BtNode root)
    {
        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(root);
        return new BehaviorGraphAsset(builder.Build());
    }

    private static BehaviorBindingProblem[] Problems(BtNode root, LeafTable? leaves = null)
    {
        BehaviorContractException failure = Assert.Throws<BehaviorContractException>(() =>
            BehaviorGraphBinding.BindLeaves(Asset(root), leaves ?? new LeafTable(), typeof(BindingOwner))
        );
        Assert.Equal(typeof(BindingOwner), failure.BrainType);
        return failure.Problems.ToArray();
    }

    private static BehaviorBindingProblem OneProblem(BtNode root) => Assert.Single(Problems(root));

    private static BtNode Recording(BehaviorTaskConfig config) => Task("test.recording", config);

    private static BehaviorTaskConfig Limit(int value) =>
        BehaviorTaskConfig.Empty.With("Limit", BehaviorTaskValue.Int(value));

    private static BehaviorTaskConfig RequiredValues() =>
        BehaviorTaskConfig
            .Empty.With("Graph", BehaviorTaskValue.AssetRef(Cached()))
            .With("Slot", BehaviorTaskValue.Identifier(1))
            .With("Mode", BehaviorTaskValue.Choice("Slow"))
            .With("Label", BehaviorTaskValue.String("x"))
            .With("Flag", BehaviorTaskValue.Bool(false))
            .With("Rate", BehaviorTaskValue.Float(0f));

    private static AssetId Cached()
    {
        AssetId id = AssetId.New();
        DataBridge.CacheManaged(id, Asset(Task("X")));
        return id;
    }

    [Fact]
    public void ACompleteConfiguration_Binds()
    {
        BehaviorLeafBinding[] bindings = BehaviorGraphBinding.BindLeaves(
            Asset(Recording(Limit(1))),
            new LeafTable(),
            typeof(BindingOwner)
        );

        Assert.NotNull(Assert.Single(bindings).TaskFactory);
    }

    [Fact]
    public void AMissingTaskType_IsNamed()
    {
        BehaviorBindingProblem problem = OneProblem(Task("test.absent", BehaviorTaskConfig.Empty));

        Assert.Equal(BehaviorBindingProblemKind.MissingTaskType, problem.Kind);
        Assert.Equal("test.absent", problem.Leaf.Name);
        Assert.Null(problem.Field);
        Assert.Contains("test.absent", problem.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void AnEngineTask_IsLeftToTheWorldAndKeepsItsLeafIndex()
    {
        BehaviorLeafBinding[] bindings = BehaviorGraphBinding.BindLeaves(
            Asset(Sequence(Task("acacia.test.absent", BehaviorTaskConfig.Empty), Recording(Limit(1)))),
            new LeafTable(),
            typeof(BindingOwner)
        );

        Assert.Equal(["acacia.test.absent", "test.recording"], bindings.Select(binding => binding.Requirement.Name));
        Assert.Null(bindings[0].TaskFactory);
        Assert.Null(bindings[0].Task);
        Assert.NotNull(bindings[1].TaskFactory);
    }

    [Fact]
    public void AMissingRequiredValue_IsNamed()
    {
        BehaviorBindingProblem problem = OneProblem(Recording(BehaviorTaskConfig.Empty));

        Assert.Equal(BehaviorBindingProblemKind.MissingRequiredValue, problem.Kind);
        Assert.Equal("Limit", problem.Field);
    }

    [Theory]
    [InlineData("Graph")]
    [InlineData("Slot")]
    [InlineData("Mode")]
    [InlineData("Label")]
    [InlineData("Flag")]
    [InlineData("Rate")]
    public void EveryRequiredKind_MustBeAuthored(string missing)
    {
        BehaviorTaskConfig config = BehaviorTaskConfig.Empty;
        foreach ((string name, BehaviorTaskValue value) in RequiredValues().Values)
        {
            if (name != missing)
            {
                config = config.With(name, value);
            }
        }

        BehaviorBindingProblem problem = OneProblem(Task("test.required-values", config));

        Assert.Equal(BehaviorBindingProblemKind.MissingRequiredValue, problem.Kind);
        Assert.Equal(missing, problem.Field);
    }

    [Fact]
    public void AnEmptyAsset_DoesNotSatisfyARequiredField()
    {
        BehaviorBindingProblem problem = OneProblem(
            Task("test.required-values", RequiredValues().With("Graph", BehaviorTaskValue.AssetRef(AssetId.Empty)))
        );

        Assert.Equal(BehaviorBindingProblemKind.MissingRequiredValue, problem.Kind);
        Assert.Equal("Graph", problem.Field);
    }

    public static TheoryData<string, BehaviorTaskValue> IncompatibleValues() =>
        new()
        {
            { "Limit", BehaviorTaskValue.Float(1f) },
            { "Label", BehaviorTaskValue.Choice("Fast") },
            { "Speed", BehaviorTaskValue.Int(1) },
            { "Loop", BehaviorTaskValue.Int(1) },
            { "Mode", BehaviorTaskValue.String("Fast") },
            { "Mode", BehaviorTaskValue.Choice("Sideways") },
            { "Slot", BehaviorTaskValue.Int(1) },
            { "Graph", BehaviorTaskValue.String("00112233-4455-6677-8899-aabbccddeeff") },
        };

    [Theory]
    [MemberData(nameof(IncompatibleValues))]
    public void AnIncompatibleValue_IsNotCoerced(string field, BehaviorTaskValue value)
    {
        BehaviorBindingProblem problem = OneProblem(Recording(Limit(1).With(field, value)));

        Assert.Equal(BehaviorBindingProblemKind.IncompatibleValue, problem.Kind);
        Assert.Equal(field, problem.Field);
    }

    [Fact]
    public void AValueNoFieldDeclares_IsNotIgnored()
    {
        BehaviorBindingProblem problem = OneProblem(Recording(Limit(1).With("Lmit", BehaviorTaskValue.Int(1))));

        Assert.Equal(BehaviorBindingProblemKind.UnknownField, problem.Kind);
        Assert.Equal("Lmit", problem.Field);
    }

    [Fact]
    public void AnAssetThatDoesNotResolve_FailsTheBind()
    {
        BehaviorBindingProblem problem = OneProblem(
            Recording(Limit(1).With("Graph", BehaviorTaskValue.AssetRef(AssetId.New())))
        );

        Assert.Equal(BehaviorBindingProblemKind.UnresolvedAsset, problem.Kind);
        Assert.Equal("Graph", problem.Field);
    }

    [Fact]
    public void AnAssetThatResolves_Binds()
    {
        BehaviorLeafBinding[] bindings = BehaviorGraphBinding.BindLeaves(
            Asset(Recording(Limit(1).With("Graph", BehaviorTaskValue.AssetRef(Cached())))),
            new LeafTable(),
            typeof(BindingOwner)
        );

        Assert.Single(bindings);
    }

    [Fact]
    public void AnEmptyOptionalAsset_Binds()
    {
        BehaviorLeafBinding[] bindings = BehaviorGraphBinding.BindLeaves(
            Asset(Recording(Limit(1).With("Graph", BehaviorTaskValue.AssetRef(AssetId.Empty)))),
            new LeafTable(),
            typeof(BindingOwner)
        );

        Assert.Single(bindings);
    }

    [Fact]
    public void EveryProblem_IsReportedTogether()
    {
        BehaviorBindingProblem[] problems = Problems(
            Sequence(
                Task("MissingMethod"),
                Task("test.absent", BehaviorTaskConfig.Empty),
                Recording(
                    BehaviorTaskConfig
                        .Empty.With("Speed", BehaviorTaskValue.Int(1))
                        .With("Nope", BehaviorTaskValue.Int(1))
                )
            )
        );

        Assert.Equal(
            new[]
            {
                BehaviorBindingProblemKind.MissingLeaf,
                BehaviorBindingProblemKind.MissingTaskType,
                BehaviorBindingProblemKind.UnknownField,
                BehaviorBindingProblemKind.MissingRequiredValue,
                BehaviorBindingProblemKind.IncompatibleValue,
            },
            problems.Select(problem => problem.Kind)
        );
    }

    [Fact]
    public void TheExceptionMessage_CarriesEveryProblem()
    {
        BehaviorContractException failure = Assert.Throws<BehaviorContractException>(() =>
            BehaviorGraphBinding.BindLeaves(
                Asset(Sequence(Task("MissingMethod"), Recording(BehaviorTaskConfig.Empty))),
                new LeafTable(),
                typeof(BindingOwner)
            )
        );

        Assert.Contains("MissingMethod", failure.Message, StringComparison.Ordinal);
        Assert.Contains("Limit", failure.Message, StringComparison.Ordinal);
        Assert.Equal(new LeafRequirement("MissingMethod", LeafKind.Task), Assert.Single(failure.MissingLeaves));
    }

    [Fact]
    public void ANodeWithoutConfiguration_NeverReachesTheRegistry()
    {
        BehaviorBindingProblem problem = OneProblem(Task("test.recording"));

        Assert.Equal(BehaviorBindingProblemKind.MissingLeaf, problem.Kind);
    }

    [Fact]
    public void AMethodNamedLikeATaskType_StaysIndependent()
    {
        var leaves = new LeafTable();
        int calls = 0;
        leaves.Task("test.recording", () =>
        {
            calls++;
            return LayerStatus.Success;
        });

        BehaviorLeafBinding[] bindings = BehaviorGraphBinding.BindLeaves(
            Asset(Sequence(Task("test.recording"), Recording(Limit(1)))),
            leaves,
            typeof(BindingOwner)
        );

        Assert.Equal(2, bindings.Length);
        Assert.Null(bindings[0].TaskFactory);
        Assert.NotNull(bindings[0].Task);
        Assert.NotNull(bindings[1].TaskFactory);
        Assert.Null(bindings[1].Task);
        Assert.Equal(LayerStatus.Success, bindings[0].Task!());
        Assert.Equal(1, calls);
    }

    [Fact]
    public void AValuelessTaskType_RefusesValues()
    {
        Assert.Single(
            BehaviorGraphBinding.BindLeaves(
                Asset(Task("test.bare", BehaviorTaskConfig.Empty)),
                new LeafTable(),
                typeof(BindingOwner)
            )
        );

        BehaviorBindingProblem problem = OneProblem(
            Task("test.bare", BehaviorTaskConfig.Empty.With("Anything", BehaviorTaskValue.Bool(true)))
        );

        Assert.Equal(BehaviorBindingProblemKind.UnknownField, problem.Kind);
    }

    [Fact]
    public void Registering_TheSameTypeTwice_KeepsTheFirst()
    {
        const string id = "test.registry-repeat";
        BehaviorTaskType first = BehaviorTaskType.Of(id, static () => new BareTask());
        BehaviorTaskRegistry.Register(first);

        BehaviorTaskRegistry.Register(BehaviorTaskType.Of(id, static () => new BareTask()));

        Assert.True(BehaviorTaskRegistry.TryGet(id, out BehaviorTaskType? held));
        Assert.Same(first, held);
    }

    [Fact]
    public void Registering_ADifferentTypeUnderATakenIdentifier_Throws()
    {
        const string id = "test.registry-conflict";
        BehaviorTaskRegistry.Register(BehaviorTaskType.Of(id, static () => new BareTask()));

        InvalidOperationException failure = Assert.Throws<InvalidOperationException>(() =>
            BehaviorTaskRegistry.Register(BehaviorTaskType.Of(id, static () => new ThrowingEnterTask()))
        );

        Assert.Contains(id, failure.Message, StringComparison.Ordinal);
        Assert.Contains(nameof(BareTask), failure.Message, StringComparison.Ordinal);
        Assert.Contains(nameof(ThrowingEnterTask), failure.Message, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData("")]
    [InlineData(".leading")]
    [InlineData("-leading")]
    [InlineData("has space")]
    [InlineData("café")]
    public void AnInvalidIdentifier_Throws(string id)
    {
        Assert.Throws<ArgumentException>(() => BehaviorTaskType.Of(id, static () => new BareTask()));
    }
}
