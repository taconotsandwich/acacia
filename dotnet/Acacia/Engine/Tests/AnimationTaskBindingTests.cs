#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Animation2D;
using Acacia.Engine.Animation3D;
using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;
using Xunit;
using static Acacia.Engine.Behavior.Bt;

namespace Acacia.Engine.Tests;

/// <summary>What reaches behavior authoring and binding: stable ids, and refusals before anything runs.</summary>
public class AnimationTaskBindingTests
{
    public static TheoryData<string, Type> Tasks() =>
        new()
        {
            { "acacia.animation.wait-for-playback", typeof(WaitForPlaybackTask) },
            { "acacia.animation.stop-playback", typeof(StopPlaybackTask) },
            { "acacia.animation2d.play-sprite-clip", typeof(PlaySpriteClipTask) },
            { "acacia.animation2d.observe-finished", typeof(ObserveSpriteFinishedTask) },
            { "acacia.animation2d.observe-frame", typeof(ObserveSpriteFrameTask) },
            { "acacia.animation3d.play-montage", typeof(PlayMontageTask) },
            { "acacia.animation3d.play-state", typeof(PlayPoseStateTask) },
            { "acacia.animation3d.queue-state", typeof(QueuePoseStateTask) },
            { "acacia.animation3d.set-float", typeof(SetPoseFloatTask) },
            { "acacia.animation3d.set-bool", typeof(SetPoseBoolTask) },
            { "acacia.animation3d.set-int", typeof(SetPoseIntTask) },
            { "acacia.animation3d.set-vector3", typeof(SetPoseVector3Task) },
            { "acacia.animation3d.fire-trigger", typeof(FirePoseTriggerTask) },
            { "acacia.animation3d.bind-float", typeof(BindPoseFloatTask) },
            { "acacia.animation3d.bind-bool", typeof(BindPoseBoolTask) },
            { "acacia.animation3d.bind-int", typeof(BindPoseIntTask) },
            { "acacia.animation3d.bind-vector3", typeof(BindPoseVector3Task) },
            { "acacia.animation3d.observe-tag", typeof(ObservePoseTagTask) },
            { "acacia.animation3d.observe-montage-slot", typeof(ObserveMontageSlotTask) },
        };

    private static BehaviorBindingProblem OneProblem(BtNode root)
    {
        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(root);
        var exception = Assert.Throws<BehaviorContractException>(() =>
            BehaviorGraphBinding.BindLeaves(new BehaviorGraphAsset(builder.Build()), new LeafTable(), typeof(object))
        );
        return Assert.Single(exception.Problems);
    }

    private static bool NativeIsAvailable =>
        NativeFfiFixture.IsAvailable("animation task binding", AnimationNativeWorld.Exports);

    [Theory]
    [MemberData(nameof(Tasks))]
    public void ATaskIsRegisteredUnderItsStableId(string id, Type task)
    {
        Assert.True(BehaviorTaskRegistry.TryGet(id, out BehaviorTaskType? type));
        Assert.Equal(task, type.TaskType);
    }

    [Fact]
    public void AnEmptyClipIsRefusedAtBinding()
    {
        BehaviorBindingProblem problem = OneProblem(
            Task(
                PlaySpriteClipTask.Id,
                BehaviorTaskConfig.Empty.With("Clip", BehaviorTaskValue.AssetRef(AssetId.Empty))
            )
        );

        Assert.Equal(BehaviorBindingProblemKind.MissingRequiredValue, problem.Kind);
        Assert.Equal("Clip", problem.Field);
    }

    [Fact]
    public void AnAssetNothingKnowsIsRefusedAtBinding()
    {
        foreach (
            (string id, string field) in new[] { (PlaySpriteClipTask.Id, "Clip"), (PlayMontageTask.Id, "Montage") }
        )
        {
            BehaviorBindingProblem problem = OneProblem(
                Task(id, BehaviorTaskConfig.Empty.With(field, BehaviorTaskValue.AssetRef(AssetId.New())))
            );

            Assert.Equal(BehaviorBindingProblemKind.UnresolvedAsset, problem.Kind);
            Assert.Equal(field, problem.Field);
        }
    }

    [Fact]
    public void AnAssetOfAnotherKindIsRefusedAtBinding()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        AssetRef<MontageAsset> montage = world.Unloadable<MontageAsset>();

        BehaviorBindingProblem problem = OneProblem(
            Task(PlaySpriteClipTask.Id, BehaviorTaskConfig.Empty.With("Clip", BehaviorTaskValue.AssetRef(montage.Id)))
        );

        Assert.Equal(BehaviorBindingProblemKind.UnresolvedAsset, problem.Kind);
    }

    [Fact]
    public void AValueOfTheWrongKindIsRefusedAtBinding()
    {
        foreach (
            (string id, BehaviorTaskConfig config, string field) in new[]
            {
                (
                    WaitForPlaybackTask.Id,
                    BehaviorTaskConfig.Empty.With("Playback", BehaviorTaskValue.Int(1)),
                    "Playback"
                ),
                (
                    WaitForPlaybackTask.Id,
                    BehaviorTaskConfig
                        .Empty.With("Playback", BehaviorTaskValue.Identifier(1))
                        .With("Until", BehaviorTaskValue.Choice("Eventually")),
                    "Until"
                ),
                (
                    StopPlaybackTask.Id,
                    BehaviorTaskConfig
                        .Empty.With("Playback", BehaviorTaskValue.Identifier(1))
                        .With("Stop", BehaviorTaskValue.String("BlendOut")),
                    "Stop"
                ),
                (
                    SetPoseFloatTask.Id,
                    BehaviorTaskConfig
                        .Empty.With("Parameter", BehaviorTaskValue.String("speed"))
                        .With("Value", BehaviorTaskValue.Bool(true)),
                    "Value"
                ),
                (
                    BindPoseIntTask.Id,
                    BehaviorTaskConfig
                        .Empty.With("Parameter", BehaviorTaskValue.Int(1))
                        .With("BlackboardKey", BehaviorTaskValue.String("combo")),
                    "Parameter"
                ),
            }
        )
        {
            BehaviorBindingProblem problem = OneProblem(Task(id, config));

            Assert.Equal(BehaviorBindingProblemKind.IncompatibleValue, problem.Kind);
            Assert.Equal(field, problem.Field);
        }
    }

    [Fact]
    public void ARequiredFieldLeftOutIsRefusedAtBinding()
    {
        foreach (
            (string id, BehaviorTaskConfig config, string field) in new[]
            {
                (PlaySpriteClipTask.Id, BehaviorTaskConfig.Empty, "Clip"),
                (PlayMontageTask.Id, BehaviorTaskConfig.Empty, "Montage"),
                (WaitForPlaybackTask.Id, BehaviorTaskConfig.Empty, "Playback"),
                (ObservePoseTagTask.Id, BehaviorTaskConfig.Empty, "Tag"),
                (
                    BindPoseFloatTask.Id,
                    BehaviorTaskConfig.Empty.With("Parameter", BehaviorTaskValue.String("speed")),
                    "BlackboardKey"
                ),
            }
        )
        {
            BehaviorBindingProblem problem = OneProblem(Task(id, config));

            Assert.Equal(BehaviorBindingProblemKind.MissingRequiredValue, problem.Kind);
            Assert.Equal(field, problem.Field);
        }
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
