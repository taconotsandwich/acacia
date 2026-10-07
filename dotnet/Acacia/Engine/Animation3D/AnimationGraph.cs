#nullable enable
using System.Collections.ObjectModel;
using System.Numerics;

namespace Acacia.Engine.Animation3D;

public readonly record struct AnimationParameterId(uint Value)
{
    public bool IsEmpty => Value == 0;
}

public readonly record struct AnimationNodeId(uint Value)
{
    public bool IsEmpty => Value == 0;
}

public readonly record struct AnimationSlotId(uint Value)
{
    public bool IsEmpty => Value == 0;
}

public readonly record struct BoneIndex(ushort Value)
{
    public static implicit operator BoneIndex(ushort value) => new(value);

    internal static bool TryFromNative(int value, out BoneIndex bone)
    {
        bone = default;
        if (value == -1)
            return false;
        if (value < 0 || value > ushort.MaxValue)
            throw new InvalidOperationException($"Skeleton bone index returned invalid value {value}.");
        bone = new BoneIndex((ushort)value);
        return true;
    }
}

public enum AnimationParameterKind : byte
{
    Float = 0,
    Bool = 1,
    Int = 2,
    Trigger = 3,
    Vector3 = 4,
}

public enum AnimationCompareOp : byte
{
    Greater = 0,
    Less = 1,
    GreaterOrEqual = 2,
    LessOrEqual = 3,
    Equal = 4,
    NotEqual = 5,
}

public enum AnimationNodeKind : byte
{
    Clip = 0,
    Blend = 1,
    BlendSpace1D = 2,
    BlendSpace2D = 3,
    AdditiveBlend = 4,
    LayerBlend = 5,
    StateMachine = 6,
    Select = 7,
    Mirror = 8,
    Inertialize = 9,
    IKTwoBone = 10,
    IKChain = 11,
    LookAt = 12,
    FootPlacement = 13,
    FullBodyIK = 14,
    MotionMatch = 15,
    MontageSlot = 16,
}

public enum ChainIKSolver : byte
{
    Ccd = 0,
    Fabrik = 1,
}

public enum FullBodyIKRootBehavior : byte
{
    PrePull = 0,
    Pinned = 1,
    Free = 2,
}

public enum AnimationAxisLimitKind : byte
{
    Free = 0,
    Limited = 1,
    Locked = 2,
}

public readonly record struct AnimationAxisLimit(AnimationAxisLimitKind Kind, float MinDegrees = 0f, float MaxDegrees = 0f)
{
    public static AnimationAxisLimit Free => default;
    public static AnimationAxisLimit Locked => new(AnimationAxisLimitKind.Locked);
    public static AnimationAxisLimit Limited(float minDegrees, float maxDegrees) => new(AnimationAxisLimitKind.Limited, minDegrees, maxDegrees);
}

public readonly record struct AnimationFloat(AnimationParameterId Id, string Name)
{
    public AnimationCondition GreaterThan(float value) => AnimationCondition.Float(this, AnimationCompareOp.Greater, value);
    public AnimationCondition LessThan(float value) => AnimationCondition.Float(this, AnimationCompareOp.Less, value);
    public AnimationCondition GreaterOrEqual(float value) => AnimationCondition.Float(this, AnimationCompareOp.GreaterOrEqual, value);
    public AnimationCondition LessOrEqual(float value) => AnimationCondition.Float(this, AnimationCompareOp.LessOrEqual, value);
    public AnimationCondition EqualTo(float value) => AnimationCondition.Float(this, AnimationCompareOp.Equal, value);
    public AnimationCondition NotEqualTo(float value) => AnimationCondition.Float(this, AnimationCompareOp.NotEqual, value);
}

public readonly record struct AnimationBool(AnimationParameterId Id, string Name)
{
    public AnimationCondition Is(bool expected = true) => AnimationCondition.Bool(this, expected);
}

public readonly record struct AnimationInt(AnimationParameterId Id, string Name)
{
    public AnimationCondition GreaterThan(int value) => AnimationCondition.Int(this, AnimationCompareOp.Greater, value);
    public AnimationCondition LessThan(int value) => AnimationCondition.Int(this, AnimationCompareOp.Less, value);
    public AnimationCondition EqualTo(int value) => AnimationCondition.Int(this, AnimationCompareOp.Equal, value);
    public AnimationCondition NotEqualTo(int value) => AnimationCondition.Int(this, AnimationCompareOp.NotEqual, value);
}

public readonly record struct AnimationTrigger(AnimationParameterId Id, string Name)
{
    public AnimationCondition Fired() => AnimationCondition.Trigger(this);
}

public readonly record struct AnimationVector3(AnimationParameterId Id, string Name);

public readonly record struct AnimationSlot(AnimationSlotId Id, string Name);

public readonly record struct AnimationPose(AnimationNodeId Id);

public readonly record struct AnimationTag(string Name)
{
    public static AnimationTag From(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        return new AnimationTag(name);
    }
}

public readonly record struct MontageSection(string Name)
{
    public static MontageSection From(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        return new MontageSection(name);
    }
}

public sealed record AnimationBoneMask(IReadOnlyList<float> Weights)
{
    public static AnimationBoneMask From(params float[] weights)
    {
        ArgumentNullException.ThrowIfNull(weights);
        if (weights.Length == 0)
            throw new ArgumentException("Bone mask must contain at least one weight.", nameof(weights));
        foreach (var weight in weights)
            AnimationGraph.RequireWeight(weight, nameof(weights));
        return new AnimationBoneMask(weights.ToArray());
    }
}

public sealed record AnimationParameterDescriptor(
    AnimationParameterId Id,
    string Name,
    AnimationParameterKind Kind,
    object? DefaultValue);

public abstract record AnimationNodeDescriptor(AnimationNodeId Id, AnimationNodeKind Kind);

public sealed record AnimationClipNodeDescriptor(
    AnimationNodeId Id,
    AnimationClipSource Clip,
    AnimationParameterId? SpeedParameter) : AnimationNodeDescriptor(Id, AnimationNodeKind.Clip);

public sealed record AnimationBlendNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId A,
    AnimationNodeId B,
    AnimationParameterId AlphaParameter) : AnimationNodeDescriptor(Id, AnimationNodeKind.Blend);

public sealed record AnimationAdditiveBlendNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Base,
    AnimationNodeId Additive,
    AnimationParameterId AlphaParameter) : AnimationNodeDescriptor(Id, AnimationNodeKind.AdditiveBlend);

public sealed record AnimationLayerBlendNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Base,
    AnimationNodeId Overlay,
    AnimationParameterId AlphaParameter,
    AnimationBoneMask? Mask) : AnimationNodeDescriptor(Id, AnimationNodeKind.LayerBlend);

public sealed record AnimationBlendSpace1DEntry(float Position, AnimationClipSource Clip);

public sealed record AnimationBlendSpace1DNodeDescriptor(
    AnimationNodeId Id,
    AnimationParameterId Parameter,
    IReadOnlyList<AnimationBlendSpace1DEntry> Entries) : AnimationNodeDescriptor(Id, AnimationNodeKind.BlendSpace1D);

public sealed record AnimationBlendSpace2DEntry(Vector2 Position, AnimationClipSource Clip);

public sealed record AnimationBlendSpace2DNodeDescriptor(
    AnimationNodeId Id,
    AnimationParameterId XParameter,
    AnimationParameterId YParameter,
    IReadOnlyList<AnimationBlendSpace2DEntry> Entries) : AnimationNodeDescriptor(Id, AnimationNodeKind.BlendSpace2D);

public sealed record AnimationStateDescriptor(string Name, AnimationNodeId Pose, IReadOnlyList<string> Tags);

public sealed record AnimationTransitionDescriptor(
    string Source,
    string Target,
    AnimationConditionDescriptor Condition,
    float Duration,
    short Priority,
    bool Interruptible);

public sealed record AnimationStateMachineNodeDescriptor(
    AnimationNodeId Id,
    IReadOnlyList<AnimationStateDescriptor> States,
    IReadOnlyList<AnimationTransitionDescriptor> Transitions) : AnimationNodeDescriptor(Id, AnimationNodeKind.StateMachine);

public sealed record AnimationSelectNodeDescriptor(
    AnimationNodeId Id,
    AnimationParameterId ConditionParameter,
    IReadOnlyList<AnimationNodeId> Branches) : AnimationNodeDescriptor(Id, AnimationNodeKind.Select);

public sealed record AnimationMirrorNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Input,
    AssetRef<MirrorMappingAsset> MirrorMap) : AnimationNodeDescriptor(Id, AnimationNodeKind.Mirror);

public sealed record AnimationInertializeNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Input,
    float Duration) : AnimationNodeDescriptor(Id, AnimationNodeKind.Inertialize);

public sealed record AnimationIKTwoBoneNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Input,
    BoneIndex Root,
    BoneIndex Mid,
    BoneIndex Tip,
    AnimationParameterId Target,
    AnimationParameterId Pole,
    AnimationParameterId Weight) : AnimationNodeDescriptor(Id, AnimationNodeKind.IKTwoBone);

public sealed record AnimationIKChainNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Input,
    IReadOnlyList<BoneIndex> Chain,
    AnimationParameterId Target,
    AnimationParameterId? Pole,
    AnimationParameterId Weight,
    ChainIKSolver Solver,
    byte MaxIterations,
    float ConvergenceThreshold,
    float SoftReach) : AnimationNodeDescriptor(Id, AnimationNodeKind.IKChain);

public sealed record AnimationLookAtNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Input,
    IReadOnlyList<BoneIndex> Chain,
    IReadOnlyList<float> ChainWeights,
    AnimationParameterId Target,
    float ClampHorizontal,
    float ClampVertical,
    float Speed) : AnimationNodeDescriptor(Id, AnimationNodeKind.LookAt);

public sealed record AnimationFootPlacementSettings(
    float RaycastHeight = 1.5f,
    float RaycastDistance = 2f,
    float FootOffset = 0.05f,
    float HipAdjustmentSpeed = 5f,
    float MaxCorrection = 0.5f);

public sealed record AnimationFootPlacementNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Input,
    BoneIndex LeftFoot,
    BoneIndex RightFoot,
    IReadOnlyList<BoneIndex> LeftIkChain,
    IReadOnlyList<BoneIndex> RightIkChain,
    BoneIndex Hip,
    AnimationFootPlacementSettings Settings) : AnimationNodeDescriptor(Id, AnimationNodeKind.FootPlacement);

public sealed record AnimationFullBodyIKEffector(
    BoneIndex Bone,
    AnimationParameterId TargetPosition,
    AnimationParameterId TargetRotation,
    float PositionAlpha = 1f,
    float RotationAlpha = 1f,
    float Strength = 1f,
    ushort ChainDepth = 4);

public sealed record AnimationFullBodyIKBoneSetting(
    BoneIndex Bone,
    float RotationStiffness = 0f,
    float PositionStiffness = 0f,
    Vector3 PreferredAngles = default,
    bool UsePreferredAngles = false,
    AnimationAxisLimit XLimit = default,
    AnimationAxisLimit YLimit = default,
    AnimationAxisLimit ZLimit = default);

public sealed record AnimationFullBodyIKSolverSettings(
    byte Iterations = 8,
    float MassMultiplier = 1f,
    bool AllowStretch = false,
    float MaxAngle = 45f,
    float OverRelaxation = 1.3f,
    FullBodyIKRootBehavior RootBehavior = FullBodyIKRootBehavior.PrePull);

public sealed record AnimationFullBodyIKNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Input,
    IReadOnlyList<AnimationFullBodyIKEffector> Effectors,
    IReadOnlyList<AnimationFullBodyIKBoneSetting> BoneSettings,
    AnimationFullBodyIKSolverSettings Solver) : AnimationNodeDescriptor(Id, AnimationNodeKind.FullBodyIK);

public sealed record AnimationMotionMatchNodeDescriptor(
    AnimationNodeId Id,
    AssetRef<MotionDatabaseAsset> Database,
    float PoseWeight,
    float TrajectoryWeight,
    byte QueryRate,
    float InertializeDuration,
    float ChangeThreshold,
    bool AsyncQueries,
    AnimationParameterId? DesiredVelocity,
    AnimationParameterId? DesiredFacing,
    float SteeringHalfLife) : AnimationNodeDescriptor(Id, AnimationNodeKind.MotionMatch);

public sealed record AnimationMontageSlotNodeDescriptor(
    AnimationNodeId Id,
    AnimationSlot Slot,
    AnimationNodeId Source,
    AnimationBoneMask? Mask) : AnimationNodeDescriptor(Id, AnimationNodeKind.MontageSlot);

public enum AnimationConditionKind : byte
{
    Bool = 0,
    Float = 1,
    Int = 2,
    Trigger = 3,
    ClipEnded = 4,
    And = 5,
    Or = 6,
    Not = 7,
}

public sealed record AnimationConditionDescriptor(
    AnimationConditionKind Kind,
    AnimationParameterId Parameter,
    AnimationCompareOp Compare,
    float FloatValue,
    int IntValue,
    bool BoolValue,
    IReadOnlyList<AnimationConditionDescriptor> Children);

public readonly struct AnimationCondition
{
    internal AnimationCondition(AnimationConditionDescriptor descriptor) => Descriptor = descriptor;

    public AnimationConditionDescriptor Descriptor { get; }
    public bool IsEmpty => Descriptor == null;

    public AnimationCondition And(AnimationCondition other)
    {
        RequireCondition(this, nameof(And));
        RequireCondition(other, nameof(other));
        return new(new AnimationConditionDescriptor(
            AnimationConditionKind.And,
            default,
            default,
            0f,
            0,
            false,
            new[] { Descriptor, other.Descriptor }));
    }

    public AnimationCondition Or(AnimationCondition other)
    {
        RequireCondition(this, nameof(Or));
        RequireCondition(other, nameof(other));
        return new(new AnimationConditionDescriptor(
            AnimationConditionKind.Or,
            default,
            default,
            0f,
            0,
            false,
            new[] { Descriptor, other.Descriptor }));
    }

    public AnimationCondition Not()
    {
        RequireCondition(this, nameof(Not));
        return new(new AnimationConditionDescriptor(
            AnimationConditionKind.Not,
            default,
            default,
            0f,
            0,
            false,
            new[] { Descriptor }));
    }

    public static AnimationCondition ClipEnded() => new(new AnimationConditionDescriptor(
        AnimationConditionKind.ClipEnded,
        default,
        default,
        0f,
        0,
        false,
        Array.Empty<AnimationConditionDescriptor>()));

    internal static AnimationCondition Bool(AnimationBool parameter, bool expected)
    {
        RequireParameter(parameter.Id, parameter.Name, nameof(parameter));
        return new(new AnimationConditionDescriptor(
            AnimationConditionKind.Bool,
            parameter.Id,
            default,
            0f,
            0,
            expected,
            Array.Empty<AnimationConditionDescriptor>()));
    }

    internal static AnimationCondition Float(AnimationFloat parameter, AnimationCompareOp op, float value)
    {
        RequireParameter(parameter.Id, parameter.Name, nameof(parameter));
        EnumGuards.ThrowIfUndefined(op, nameof(op));
        AnimationGraph.RequireFinite(value, nameof(value));
        return new(new AnimationConditionDescriptor(
            AnimationConditionKind.Float,
            parameter.Id,
            op,
            value,
            0,
            false,
            Array.Empty<AnimationConditionDescriptor>()));
    }

    internal static AnimationCondition Int(AnimationInt parameter, AnimationCompareOp op, int value)
    {
        RequireParameter(parameter.Id, parameter.Name, nameof(parameter));
        EnumGuards.ThrowIfUndefined(op, nameof(op));
        return new(new AnimationConditionDescriptor(
            AnimationConditionKind.Int,
            parameter.Id,
            op,
            0f,
            value,
            false,
            Array.Empty<AnimationConditionDescriptor>()));
    }

    internal static AnimationCondition Trigger(AnimationTrigger parameter)
    {
        RequireParameter(parameter.Id, parameter.Name, nameof(parameter));
        return new(new AnimationConditionDescriptor(
            AnimationConditionKind.Trigger,
            parameter.Id,
            default,
            0f,
            0,
            false,
            Array.Empty<AnimationConditionDescriptor>()));
    }

    private static void RequireCondition(AnimationCondition condition, string name)
    {
        if (condition.IsEmpty)
            throw new ArgumentException("Animation condition is empty.", name);
    }

    private static void RequireParameter(AnimationParameterId id, string parameterName, string argumentName)
    {
        if (id.IsEmpty || string.IsNullOrWhiteSpace(parameterName))
            throw new ArgumentException("Animation parameter handle is empty.", argumentName);
    }
}

public sealed class AnimationGraphDescriptor
{
    internal AnimationGraphDescriptor(
        string name,
        AssetRef<SkeletonAsset> skeleton,
        IReadOnlyList<AnimationParameterDescriptor> parameters,
        IReadOnlyList<AnimationSlot> slots,
        IReadOnlyList<AnimationNodeDescriptor> nodes,
        AnimationNodeId output)
    {
        Name = name;
        Skeleton = skeleton;
        Parameters = new ReadOnlyCollection<AnimationParameterDescriptor>(parameters.ToArray());
        Slots = new ReadOnlyCollection<AnimationSlot>(slots.ToArray());
        Nodes = new ReadOnlyCollection<AnimationNodeDescriptor>(nodes.ToArray());
        Output = output;
    }

    public string Name { get; }
    public AssetRef<SkeletonAsset> Skeleton { get; }
    public IReadOnlyList<AnimationParameterDescriptor> Parameters { get; }
    public IReadOnlyList<AnimationSlot> Slots { get; }
    public IReadOnlyList<AnimationNodeDescriptor> Nodes { get; }
    public AnimationNodeId Output { get; }
}
