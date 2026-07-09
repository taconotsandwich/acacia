#nullable enable
using System.Collections.ObjectModel;
using System.Text;
using System.Numerics;

namespace Acacia.Engine;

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

public sealed record AnimationClip3DNodeDescriptor(
    AnimationNodeId Id,
    AssetRef<AnimationClip3D> Clip,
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

public sealed record AnimationBlendSpace1DEntry(float Position, AssetRef<AnimationClip3D> Clip);

public sealed record AnimationBlendSpace1DNodeDescriptor(
    AnimationNodeId Id,
    AnimationParameterId Parameter,
    IReadOnlyList<AnimationBlendSpace1DEntry> Entries) : AnimationNodeDescriptor(Id, AnimationNodeKind.BlendSpace1D);

public sealed record AnimationBlendSpace2DEntry(Vector2 Position, AssetRef<AnimationClip3D> Clip);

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
    AnimationParameterId Weight,
    ChainIKSolver Solver,
    byte MaxIterations,
    float ConvergenceThreshold) : AnimationNodeDescriptor(Id, AnimationNodeKind.IKChain);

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
    bool UsePreferredAngles = false);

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
    float ChangeThreshold) : AnimationNodeDescriptor(Id, AnimationNodeKind.MotionMatch);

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

public sealed class AnimationGraph
{
    private readonly List<AnimationParameterDescriptor> _parameters = new();
    private readonly Dictionary<string, AnimationParameterId> _parameterNames = new(StringComparer.Ordinal);
    private readonly List<AnimationSlot> _slots = new();
    private readonly Dictionary<string, AnimationSlot> _slotNames = new(StringComparer.Ordinal);
    private readonly List<AnimationNodeDescriptor> _nodes = new();
    private uint _nextParameterId = 1;
    private uint _nextSlotId = 1;
    private uint _nextNodeId = 1;
    private AnimationNodeId _output;

    private AnimationGraph(string name, AssetRef<SkeletonAsset> skeleton)
    {
        Name = name;
        Skeleton = skeleton;
    }

    public string Name { get; }
    public AssetRef<SkeletonAsset> Skeleton { get; }

    public static AnimationGraph Create(string name, AssetRef<SkeletonAsset> skeleton = default)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        return new AnimationGraph(name, skeleton);
    }

    public AnimationFloat Float(string name, float defaultValue = 0f)
    {
        RequireFinite(defaultValue, nameof(defaultValue));
        var id = AddParameter(name, AnimationParameterKind.Float, defaultValue);
        return new AnimationFloat(id, name);
    }

    public AnimationBool Bool(string name, bool defaultValue = false)
    {
        var id = AddParameter(name, AnimationParameterKind.Bool, defaultValue);
        return new AnimationBool(id, name);
    }

    public AnimationInt Int(string name, int defaultValue = 0)
    {
        var id = AddParameter(name, AnimationParameterKind.Int, defaultValue);
        return new AnimationInt(id, name);
    }

    public AnimationTrigger Trigger(string name)
    {
        var id = AddParameter(name, AnimationParameterKind.Trigger, null);
        return new AnimationTrigger(id, name);
    }

    public AnimationVector3 Vector3(string name, Vector3 defaultValue = default)
    {
        RequireFinite(defaultValue, nameof(defaultValue));
        var id = AddParameter(name, AnimationParameterKind.Vector3, defaultValue);
        return new AnimationVector3(id, name);
    }

    public AnimationSlot Slot(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        if (_slotNames.TryGetValue(name, out var existing))
            return existing;

        var slot = new AnimationSlot(new AnimationSlotId(_nextSlotId++), name);
        _slotNames.Add(name, slot);
        _slots.Add(slot);
        return slot;
    }

    public AnimationPose Clip(AssetRef<AnimationClip3D> clip, AnimationFloat? speed = null)
    {
        RequireAsset(clip, nameof(clip));
        if (speed.HasValue)
            RequireParameter(speed.Value.Id, nameof(speed));
        return AddNode(new AnimationClip3DNodeDescriptor(NextNode(), clip, speed?.Id));
    }

    public AnimationPose Blend(AnimationPose a, AnimationPose b, AnimationFloat alpha)
    {
        RequirePose(a, nameof(a));
        RequirePose(b, nameof(b));
        RequireParameter(alpha.Id, nameof(alpha));
        return AddNode(new AnimationBlendNodeDescriptor(NextNode(), a.Id, b.Id, alpha.Id));
    }

    public AnimationPose AdditiveBlend(AnimationPose basePose, AnimationPose additive, AnimationFloat alpha)
    {
        RequirePose(basePose, nameof(basePose));
        RequirePose(additive, nameof(additive));
        RequireParameter(alpha.Id, nameof(alpha));
        return AddNode(new AnimationAdditiveBlendNodeDescriptor(NextNode(), basePose.Id, additive.Id, alpha.Id));
    }

    public AnimationPose LayerBlend(
        AnimationPose basePose,
        AnimationPose overlay,
        AnimationFloat alpha,
        AnimationBoneMask? mask = null)
    {
        RequirePose(basePose, nameof(basePose));
        RequirePose(overlay, nameof(overlay));
        RequireParameter(alpha.Id, nameof(alpha));
        RequireBoneMask(mask, nameof(mask));
        return AddNode(new AnimationLayerBlendNodeDescriptor(NextNode(), basePose.Id, overlay.Id, alpha.Id, mask));
    }

    public AnimationBlendSpace1DBuilder BlendSpace1D(AnimationFloat parameter)
    {
        RequireParameter(parameter.Id, nameof(parameter));
        return new AnimationBlendSpace1DBuilder(this, parameter);
    }

    public AnimationBlendSpace2DBuilder BlendSpace2D(AnimationFloat x, AnimationFloat y)
    {
        RequireParameter(x.Id, nameof(x));
        RequireParameter(y.Id, nameof(y));
        return new AnimationBlendSpace2DBuilder(this, x, y);
    }

    public AnimationStateMachineBuilder StateMachine() => new(this);

    public AnimationPose Select(AnimationInt parameter, params AnimationPose[] branches)
    {
        ArgumentNullException.ThrowIfNull(branches);
        RequireParameter(parameter.Id, nameof(parameter));
        if (branches.Length == 0)
            throw new ArgumentException("Select requires at least one branch.", nameof(branches));
        foreach (var branch in branches)
            RequirePose(branch, nameof(branches));
        return AddNode(new AnimationSelectNodeDescriptor(
            NextNode(),
            parameter.Id,
            branches.Select(branch => branch.Id).ToArray()));
    }

    public AnimationPose Mirror(AnimationPose input, AssetRef<MirrorMappingAsset> mirrorMap)
    {
        RequirePose(input, nameof(input));
        RequireAsset(mirrorMap, nameof(mirrorMap));
        return AddNode(new AnimationMirrorNodeDescriptor(NextNode(), input.Id, mirrorMap));
    }

    public AnimationPose Inertialize(AnimationPose input, float duration)
    {
        RequirePose(input, nameof(input));
        RequireNonNegative(duration, nameof(duration));
        return AddNode(new AnimationInertializeNodeDescriptor(NextNode(), input.Id, duration));
    }

    public AnimationPose IKTwoBone(
        AnimationPose input,
        BoneIndex root,
        BoneIndex mid,
        BoneIndex tip,
        AnimationVector3 target,
        AnimationVector3 pole,
        AnimationFloat weight)
    {
        RequirePose(input, nameof(input));
        RequireParameter(target.Id, nameof(target));
        RequireParameter(pole.Id, nameof(pole));
        RequireParameter(weight.Id, nameof(weight));
        return AddNode(new AnimationIKTwoBoneNodeDescriptor(NextNode(), input.Id, root, mid, tip, target.Id, pole.Id, weight.Id));
    }

    public AnimationPose IKChain(
        AnimationPose input,
        IReadOnlyList<BoneIndex> chain,
        AnimationVector3 target,
        AnimationFloat weight,
        ChainIKSolver solver = ChainIKSolver.Fabrik,
        byte maxIterations = 10,
        float convergenceThreshold = 0.001f)
    {
        ArgumentNullException.ThrowIfNull(chain);
        RequirePose(input, nameof(input));
        RequireParameter(target.Id, nameof(target));
        RequireParameter(weight.Id, nameof(weight));
        EnumGuards.ThrowIfUndefined(solver, nameof(solver));
        if (chain.Count < 2)
            throw new ArgumentException("IK chain requires at least two bones.", nameof(chain));
        if (maxIterations == 0)
            throw new ArgumentOutOfRangeException(nameof(maxIterations), maxIterations, "IK max iterations must be greater than zero.");
        RequireNonNegative(convergenceThreshold, nameof(convergenceThreshold));
        return AddNode(new AnimationIKChainNodeDescriptor(
            NextNode(),
            input.Id,
            chain.ToArray(),
            target.Id,
            weight.Id,
            solver,
            maxIterations,
            convergenceThreshold));
    }

    public AnimationPose LookAt(
        AnimationPose input,
        IReadOnlyList<BoneIndex> chain,
        AnimationVector3 target,
        IReadOnlyList<float>? chainWeights = null,
        float clampHorizontal = 90f,
        float clampVertical = 60f,
        float speed = 10f)
    {
        ArgumentNullException.ThrowIfNull(chain);
        RequirePose(input, nameof(input));
        RequireParameter(target.Id, nameof(target));
        if (chain.Count == 0)
            throw new ArgumentException("LookAt requires at least one bone.", nameof(chain));
        var weights = chainWeights?.ToArray() ?? Enumerable.Repeat(1f, chain.Count).ToArray();
        if (weights.Length != chain.Count)
            throw new ArgumentException("LookAt chain weights must match the bone chain length.", nameof(chainWeights));
        foreach (var weight in weights)
            RequireWeight(weight, nameof(chainWeights));
        RequireNonNegative(clampHorizontal, nameof(clampHorizontal));
        RequireNonNegative(clampVertical, nameof(clampVertical));
        RequireNonNegative(speed, nameof(speed));
        return AddNode(new AnimationLookAtNodeDescriptor(
            NextNode(),
            input.Id,
            chain.ToArray(),
            weights,
            target.Id,
            clampHorizontal,
            clampVertical,
            speed));
    }

    public AnimationPose FootPlacement(
        AnimationPose input,
        BoneIndex leftFoot,
        BoneIndex rightFoot,
        IReadOnlyList<BoneIndex> leftIkChain,
        IReadOnlyList<BoneIndex> rightIkChain,
        BoneIndex hip,
        AnimationFootPlacementSettings? settings = null)
    {
        RequirePose(input, nameof(input));
        var leftChain = RequireChain3(leftIkChain, nameof(leftIkChain));
        var rightChain = RequireChain3(rightIkChain, nameof(rightIkChain));
        var resolvedSettings = settings ?? new AnimationFootPlacementSettings();
        RequireFootPlacementSettings(resolvedSettings, nameof(settings));
        return AddNode(new AnimationFootPlacementNodeDescriptor(
            NextNode(),
            input.Id,
            leftFoot,
            rightFoot,
            leftChain,
            rightChain,
            hip,
            resolvedSettings));
    }

    public AnimationFullBodyIKEffector FullBodyIKEffector(
        BoneIndex bone,
        AnimationVector3 targetPosition,
        AnimationVector3 targetRotation,
        float positionAlpha = 1f,
        float rotationAlpha = 1f,
        float strength = 1f,
        ushort chainDepth = 4)
    {
        RequireParameter(targetPosition.Id, nameof(targetPosition));
        RequireParameter(targetRotation.Id, nameof(targetRotation));
        RequireWeight(positionAlpha, nameof(positionAlpha));
        RequireWeight(rotationAlpha, nameof(rotationAlpha));
        RequireWeight(strength, nameof(strength));
        if (chainDepth == 0)
            throw new ArgumentOutOfRangeException(nameof(chainDepth), chainDepth, "FullBodyIK chain depth must be greater than zero.");
        return new(
            bone,
            targetPosition.Id,
            targetRotation.Id,
            positionAlpha,
            rotationAlpha,
            strength,
            chainDepth);
    }

    public AnimationPose FullBodyIK(
        AnimationPose input,
        IReadOnlyList<AnimationFullBodyIKEffector> effectors,
        IReadOnlyList<AnimationFullBodyIKBoneSetting>? boneSettings = null,
        AnimationFullBodyIKSolverSettings? solver = null)
    {
        ArgumentNullException.ThrowIfNull(effectors);
        RequirePose(input, nameof(input));
        if (effectors.Count == 0)
            throw new ArgumentException("FullBodyIK requires at least one effector.", nameof(effectors));
        var resolvedEffectors = effectors.ToArray();
        foreach (var effector in resolvedEffectors)
            RequireEffector(effector, nameof(effectors));

        var resolvedBoneSettings = boneSettings?.ToArray() ?? Array.Empty<AnimationFullBodyIKBoneSetting>();
        foreach (var setting in resolvedBoneSettings)
            RequireBoneSetting(setting, nameof(boneSettings));

        var resolvedSolver = solver ?? new AnimationFullBodyIKSolverSettings();
        RequireFullBodyIKSolver(resolvedSolver, nameof(solver));
        return AddNode(new AnimationFullBodyIKNodeDescriptor(
            NextNode(),
            input.Id,
            resolvedEffectors,
            resolvedBoneSettings,
            resolvedSolver));
    }

    public AnimationPose MotionMatch(
        AssetRef<MotionDatabaseAsset> database,
        float poseWeight = 1f,
        float trajectoryWeight = 1f,
        byte queryRate = 1,
        float inertializeDuration = 0.15f,
        float changeThreshold = 0.1f)
    {
        RequireAsset(database, nameof(database));
        RequireNonNegative(poseWeight, nameof(poseWeight));
        RequireNonNegative(trajectoryWeight, nameof(trajectoryWeight));
        if (queryRate == 0)
            throw new ArgumentOutOfRangeException(nameof(queryRate), queryRate, "MotionMatch query rate must be greater than zero.");
        RequireNonNegative(inertializeDuration, nameof(inertializeDuration));
        RequireNonNegative(changeThreshold, nameof(changeThreshold));
        return AddNode(new AnimationMotionMatchNodeDescriptor(
            NextNode(),
            database,
            poseWeight,
            trajectoryWeight,
            queryRate,
            inertializeDuration,
            changeThreshold));
    }

    public AnimationPose MontageSlot(AnimationSlot slot, AnimationPose source, AnimationBoneMask? mask = null) =>
        AddMontageSlot(slot, source, mask);

    public void Output(AnimationPose pose)
    {
        RequirePose(pose, nameof(pose));
        _output = pose.Id;
    }

    public AnimationGraphDescriptor Build()
    {
        if (_output.IsEmpty)
            throw new InvalidOperationException("Animation graph has no output pose.");
        return new AnimationGraphDescriptor(Name, Skeleton, _parameters, _slots, _nodes, _output);
    }

    internal AnimationPose AddBlendSpace1D(AnimationFloat parameter, IReadOnlyList<AnimationBlendSpace1DEntry> entries)
    {
        ArgumentNullException.ThrowIfNull(entries);
        if (entries.Count == 0)
            throw new InvalidOperationException("BlendSpace1D requires at least one entry.");
        return AddNode(new AnimationBlendSpace1DNodeDescriptor(NextNode(), parameter.Id, entries.ToArray()));
    }

    internal AnimationPose AddBlendSpace2D(AnimationFloat x, AnimationFloat y, IReadOnlyList<AnimationBlendSpace2DEntry> entries)
    {
        ArgumentNullException.ThrowIfNull(entries);
        if (entries.Count == 0)
            throw new InvalidOperationException("BlendSpace2D requires at least one entry.");
        return AddNode(new AnimationBlendSpace2DNodeDescriptor(NextNode(), x.Id, y.Id, entries.ToArray()));
    }

    internal AnimationPose AddStateMachine(
        IReadOnlyList<AnimationStateDescriptor> states,
        IReadOnlyList<AnimationTransitionDescriptor> transitions)
    {
        ArgumentNullException.ThrowIfNull(states);
        ArgumentNullException.ThrowIfNull(transitions);
        if (states.Count == 0)
            throw new InvalidOperationException("StateMachine requires at least one state.");
        var names = new HashSet<string>(states.Select(state => state.Name), StringComparer.Ordinal);
        foreach (var transition in transitions)
        {
            if (!string.Equals(transition.Source, AnimationStateMachineBuilder.AnyState, StringComparison.Ordinal)
                && !names.Contains(transition.Source))
                throw new InvalidOperationException($"Animation transition source state '{transition.Source}' does not exist.");
            if (!names.Contains(transition.Target))
                throw new InvalidOperationException($"Animation transition target state '{transition.Target}' does not exist.");
        }
        return AddNode(new AnimationStateMachineNodeDescriptor(NextNode(), states.ToArray(), transitions.ToArray()));
    }

    private AnimationPose AddMontageSlot(AnimationSlot slot, AnimationPose source, AnimationBoneMask? mask)
    {
        RequireSlot(slot, nameof(slot));
        RequirePose(source, nameof(source));
        RequireBoneMask(mask, nameof(mask));
        return AddNode(new AnimationMontageSlotNodeDescriptor(NextNode(), slot, source.Id, mask));
    }

    private AnimationParameterId AddParameter(string name, AnimationParameterKind kind, object? defaultValue)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        if (_parameterNames.ContainsKey(name))
            throw new InvalidOperationException($"Animation parameter '{name}' already exists.");

        var id = new AnimationParameterId(_nextParameterId++);
        _parameterNames.Add(name, id);
        _parameters.Add(new AnimationParameterDescriptor(id, name, kind, defaultValue));
        return id;
    }

    private AnimationNodeId NextNode() => new(_nextNodeId++);

    private AnimationPose AddNode(AnimationNodeDescriptor descriptor)
    {
        _nodes.Add(descriptor);
        return new AnimationPose(descriptor.Id);
    }

    private static void RequireAsset<T>(AssetRef<T> asset, string name) where T : Asset
    {
        if (asset.IsEmpty)
            throw new ArgumentException("Asset reference must not be empty.", name);
    }

    private static void RequireParameter(AnimationParameterId id, string name)
    {
        if (id.IsEmpty)
            throw new ArgumentException("Animation parameter handle is empty.", name);
    }

    private static void RequirePose(AnimationPose pose, string name)
    {
        if (pose.Id.IsEmpty)
            throw new ArgumentException("Animation pose handle is empty.", name);
    }

    private static void RequireSlot(AnimationSlot slot, string name)
    {
        if (slot.Id.IsEmpty || string.IsNullOrWhiteSpace(slot.Name))
            throw new ArgumentException("Animation slot handle is empty.", name);
    }

    private static BoneIndex[] RequireChain3(IReadOnlyList<BoneIndex> chain, string name)
    {
        ArgumentNullException.ThrowIfNull(chain);
        if (chain.Count != 3)
            throw new ArgumentException("Foot placement IK chains must contain exactly three bones.", name);
        return chain.ToArray();
    }

    internal static void RequireFinite(float value, string name)
    {
        if (!float.IsFinite(value))
            throw new ArgumentOutOfRangeException(name, value, "Value must be finite.");
    }

    internal static void RequireFinite(Vector2 value, string name)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y))
            throw new ArgumentOutOfRangeException(name, value, "Vector components must be finite.");
    }

    internal static void RequireFinite(Vector3 value, string name)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y) || !float.IsFinite(value.Z))
            throw new ArgumentOutOfRangeException(name, value, "Vector components must be finite.");
    }

    internal static void RequireNonNegative(float value, string name)
    {
        RequireFinite(value, name);
        if (value < 0f)
            throw new ArgumentOutOfRangeException(name, value, "Value must be greater than or equal to zero.");
    }

    internal static void RequireWeight(float value, string name)
    {
        RequireFinite(value, name);
        if (value < 0f || value > 1f)
            throw new ArgumentOutOfRangeException(name, value, "Weight must be between zero and one.");
    }

    internal static void RequireBoneMask(AnimationBoneMask? mask, string name)
    {
        if (mask == null)
            return;

        ArgumentNullException.ThrowIfNull(mask.Weights);
        if (mask.Weights.Count == 0)
            throw new ArgumentException("Bone mask must contain at least one weight.", name);
        foreach (var weight in mask.Weights)
            RequireWeight(weight, name);
    }

    private static void RequireFootPlacementSettings(AnimationFootPlacementSettings settings, string name)
    {
        ArgumentNullException.ThrowIfNull(settings);
        RequireNonNegative(settings.RaycastHeight, name);
        RequireNonNegative(settings.RaycastDistance, name);
        RequireFinite(settings.FootOffset, name);
        RequireNonNegative(settings.HipAdjustmentSpeed, name);
        RequireNonNegative(settings.MaxCorrection, name);
    }

    private static void RequireEffector(AnimationFullBodyIKEffector effector, string name)
    {
        ArgumentNullException.ThrowIfNull(effector);
        RequireParameter(effector.TargetPosition, name);
        RequireParameter(effector.TargetRotation, name);
        RequireWeight(effector.PositionAlpha, name);
        RequireWeight(effector.RotationAlpha, name);
        RequireWeight(effector.Strength, name);
        if (effector.ChainDepth == 0)
            throw new ArgumentOutOfRangeException(name, effector.ChainDepth, "FullBodyIK chain depth must be greater than zero.");
    }

    private static void RequireBoneSetting(AnimationFullBodyIKBoneSetting setting, string name)
    {
        ArgumentNullException.ThrowIfNull(setting);
        RequireNonNegative(setting.RotationStiffness, name);
        RequireNonNegative(setting.PositionStiffness, name);
        RequireFinite(setting.PreferredAngles, name);
    }

    private static void RequireFullBodyIKSolver(AnimationFullBodyIKSolverSettings solver, string name)
    {
        ArgumentNullException.ThrowIfNull(solver);
        if (solver.Iterations == 0)
            throw new ArgumentOutOfRangeException(name, solver.Iterations, "FullBodyIK iterations must be greater than zero.");
        RequireNonNegative(solver.MassMultiplier, name);
        RequireNonNegative(solver.MaxAngle, name);
        RequireNonNegative(solver.OverRelaxation, name);
        EnumGuards.ThrowIfUndefined(solver.RootBehavior, name);
    }
}

public sealed class AnimationBlendSpace1DBuilder
{
    private readonly AnimationGraph _graph;
    private readonly AnimationFloat _parameter;
    private readonly List<AnimationBlendSpace1DEntry> _entries = new();
    private AnimationPose? _built;

    internal AnimationBlendSpace1DBuilder(AnimationGraph graph, AnimationFloat parameter)
    {
        _graph = graph;
        _parameter = parameter;
    }

    public AnimationBlendSpace1DBuilder Entry(float position, AssetRef<AnimationClip3D> clip)
    {
        EnsureNotBuilt();
        AnimationGraph.RequireFinite(position, nameof(position));
        if (clip.IsEmpty)
            throw new ArgumentException("Clip reference must not be empty.", nameof(clip));
        _entries.Add(new AnimationBlendSpace1DEntry(position, clip));
        return this;
    }

    public AnimationPose Build() => _built ??= _graph.AddBlendSpace1D(_parameter, _entries);

    public static implicit operator AnimationPose(AnimationBlendSpace1DBuilder builder) => builder.Build();

    private void EnsureNotBuilt()
    {
        if (_built.HasValue)
            throw new InvalidOperationException("BlendSpace1D has already been built.");
    }
}

public sealed class AnimationBlendSpace2DBuilder
{
    private readonly AnimationGraph _graph;
    private readonly AnimationFloat _x;
    private readonly AnimationFloat _y;
    private readonly List<AnimationBlendSpace2DEntry> _entries = new();
    private AnimationPose? _built;

    internal AnimationBlendSpace2DBuilder(AnimationGraph graph, AnimationFloat x, AnimationFloat y)
    {
        _graph = graph;
        _x = x;
        _y = y;
    }

    public AnimationBlendSpace2DBuilder Entry(Vector2 position, AssetRef<AnimationClip3D> clip)
    {
        EnsureNotBuilt();
        AnimationGraph.RequireFinite(position, nameof(position));
        if (clip.IsEmpty)
            throw new ArgumentException("Clip reference must not be empty.", nameof(clip));
        _entries.Add(new AnimationBlendSpace2DEntry(position, clip));
        return this;
    }

    public AnimationPose Build() => _built ??= _graph.AddBlendSpace2D(_x, _y, _entries);

    public static implicit operator AnimationPose(AnimationBlendSpace2DBuilder builder) => builder.Build();

    private void EnsureNotBuilt()
    {
        if (_built.HasValue)
            throw new InvalidOperationException("BlendSpace2D has already been built.");
    }
}

public sealed class AnimationStateMachineBuilder
{
    public const string AnyState = "Any";

    private readonly AnimationGraph _graph;
    private readonly List<AnimationStateDescriptor> _states = new();
    private readonly List<AnimationTransitionDescriptor> _transitions = new();
    private AnimationPose? _built;

    internal AnimationStateMachineBuilder(AnimationGraph graph) => _graph = graph;

    public AnimationStateMachineBuilder State(string name, AnimationPose pose, params string[] tags)
    {
        EnsureNotBuilt();
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        if (string.Equals(name, AnyState, StringComparison.Ordinal))
            throw new ArgumentException($"'{AnyState}' is reserved for any-state transitions.", nameof(name));
        if (pose.Id.IsEmpty)
            throw new ArgumentException("Animation pose handle is empty.", nameof(pose));
        if (_states.Any(state => state.Name == name))
            throw new InvalidOperationException($"Animation state '{name}' already exists.");
        ArgumentNullException.ThrowIfNull(tags);
        foreach (var tag in tags)
            ArgumentException.ThrowIfNullOrWhiteSpace(tag);
        _states.Add(new AnimationStateDescriptor(name, pose.Id, tags.ToArray()));
        return this;
    }

    public AnimationStateMachineBuilder Transition(
        string source,
        string target,
        AnimationCondition condition,
        float duration = 0.15f,
        short priority = 0,
        bool interruptible = true)
    {
        EnsureNotBuilt();
        ArgumentException.ThrowIfNullOrWhiteSpace(source);
        ArgumentException.ThrowIfNullOrWhiteSpace(target);
        if (condition.IsEmpty)
            throw new ArgumentException("Animation transition condition is empty.", nameof(condition));
        AnimationGraph.RequireNonNegative(duration, nameof(duration));
        _transitions.Add(new AnimationTransitionDescriptor(
            source,
            target,
            condition.Descriptor,
            duration,
            priority,
            interruptible));
        return this;
    }

    public AnimationPose Build() => _built ??= _graph.AddStateMachine(_states, _transitions);

    public static implicit operator AnimationPose(AnimationStateMachineBuilder builder) => builder.Build();

    private void EnsureNotBuilt()
    {
        if (_built.HasValue)
            throw new InvalidOperationException("StateMachine has already been built.");
    }
}

public sealed class AnimationGraphAsset : AcaciaData
{
    public AnimationGraphDescriptor? Descriptor { get; set; }

    public byte[] ToRuntimeBytes()
    {
        if (Descriptor == null)
            throw new InvalidOperationException("Animation graph asset has no descriptor.");
        return AnimationGraphBinary.Write(Descriptor);
    }
}

[AssetCatalogType("Skeleton")]
public sealed class SkeletonAsset : Asset;

[AssetCatalogType("BoneMask")]
public sealed class BoneMaskAsset : Asset;

[AssetCatalogType("MirrorMapping")]
public sealed class MirrorMappingAsset : Asset;

[AssetCatalogType("MotionDatabase")]
public sealed class MotionDatabaseAsset : Asset;

internal static class AnimationGraphBinary
{
    private static readonly byte[] Magic = Encoding.ASCII.GetBytes("ACAG");
    private const ushort Version = 1;

    internal static byte[] Write(AnimationGraphDescriptor descriptor)
    {
        ArgumentNullException.ThrowIfNull(descriptor);
        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream, RuntimeReferenceGuards.StrictUtf8, leaveOpen: true);

        writer.Write(Magic);
        writer.Write(Version);
        writer.Write((ushort)0);
        WriteAsset(writer, descriptor.Skeleton.Id);

        writer.Write((uint)descriptor.Parameters.Count);
        foreach (var parameter in descriptor.Parameters)
            WriteParameter(writer, parameter);

        writer.Write((uint)descriptor.Slots.Count);
        foreach (var slot in descriptor.Slots)
        {
            if (slot.Id.IsEmpty || string.IsNullOrWhiteSpace(slot.Name))
                throw new InvalidOperationException("Animation slot handle is empty.");
            writer.Write(slot.Id.Value);
            WriteString(writer, slot.Name);
        }

        writer.Write((uint)descriptor.Nodes.Count);
        foreach (var node in descriptor.Nodes)
            WriteNode(writer, node);

        if (descriptor.Output.IsEmpty)
            throw new InvalidOperationException("Animation graph has no output pose.");
        writer.Write(descriptor.Output.Value);
        writer.Flush();
        return stream.ToArray();
    }

    private static void WriteParameter(BinaryWriter writer, AnimationParameterDescriptor parameter)
    {
        ArgumentNullException.ThrowIfNull(parameter);
        EnumGuards.ThrowIfUndefined(parameter.Kind, nameof(parameter));
        if (parameter.Id.IsEmpty || string.IsNullOrWhiteSpace(parameter.Name))
            throw new InvalidOperationException("Animation parameter handle is empty.");
        writer.Write(parameter.Id.Value);
        WriteString(writer, parameter.Name);
        writer.Write((byte)parameter.Kind);
        switch (parameter.Kind)
        {
            case AnimationParameterKind.Float:
                if (parameter.DefaultValue is float defaultFloat)
                    AnimationGraph.RequireFinite(defaultFloat, nameof(parameter));
                writer.Write(parameter.DefaultValue is float f ? f : 0f);
                break;
            case AnimationParameterKind.Bool:
                writer.Write((byte)(parameter.DefaultValue is bool b && b ? 1 : 0));
                break;
            case AnimationParameterKind.Int:
                writer.Write(parameter.DefaultValue is int i ? i : 0);
                break;
            case AnimationParameterKind.Trigger:
                break;
            case AnimationParameterKind.Vector3:
                if (parameter.DefaultValue is Vector3 defaultVector)
                    AnimationGraph.RequireFinite(defaultVector, nameof(parameter));
                WriteVector3(writer, parameter.DefaultValue is Vector3 v ? v : default);
                break;
            default:
                throw new InvalidOperationException($"Unknown animation parameter kind '{parameter.Kind}'.");
        }
    }

    private static void WriteNode(BinaryWriter writer, AnimationNodeDescriptor node)
    {
        ArgumentNullException.ThrowIfNull(node);
        EnumGuards.ThrowIfUndefined(node.Kind, nameof(node));
        if (node.Id.IsEmpty)
            throw new InvalidOperationException("Animation node handle is empty.");
        writer.Write((byte)node.Kind);
        writer.Write(node.Id.Value);

        switch (node)
        {
            case AnimationClip3DNodeDescriptor clip:
                RequireAsset(clip.Clip, nameof(clip));
                WriteAsset(writer, clip.Clip.Id);
                WriteOptionalParameter(writer, clip.SpeedParameter);
                break;
            case AnimationBlendNodeDescriptor blend:
                RequireNodeId(blend.A, nameof(blend));
                RequireNodeId(blend.B, nameof(blend));
                RequireParameterId(blend.AlphaParameter, nameof(blend));
                writer.Write(blend.A.Value);
                writer.Write(blend.B.Value);
                writer.Write(blend.AlphaParameter.Value);
                break;
            case AnimationBlendSpace1DNodeDescriptor blendSpace:
                ArgumentNullException.ThrowIfNull(blendSpace.Entries);
                RequireParameterId(blendSpace.Parameter, nameof(blendSpace));
                writer.Write(blendSpace.Parameter.Value);
                writer.Write((uint)blendSpace.Entries.Count);
                foreach (var entry in blendSpace.Entries)
                {
                    AnimationGraph.RequireFinite(entry.Position, nameof(blendSpace));
                    if (entry.Clip.IsEmpty)
                        throw new InvalidOperationException("BlendSpace1D entry clip reference must not be empty.");
                    writer.Write(entry.Position);
                    WriteAsset(writer, entry.Clip.Id);
                }
                break;
            case AnimationBlendSpace2DNodeDescriptor blendSpace:
                ArgumentNullException.ThrowIfNull(blendSpace.Entries);
                RequireParameterId(blendSpace.XParameter, nameof(blendSpace));
                RequireParameterId(blendSpace.YParameter, nameof(blendSpace));
                writer.Write(blendSpace.XParameter.Value);
                writer.Write(blendSpace.YParameter.Value);
                writer.Write((uint)blendSpace.Entries.Count);
                foreach (var entry in blendSpace.Entries)
                {
                    AnimationGraph.RequireFinite(entry.Position, nameof(blendSpace));
                    if (entry.Clip.IsEmpty)
                        throw new InvalidOperationException("BlendSpace2D entry clip reference must not be empty.");
                    writer.Write(entry.Position.X);
                    writer.Write(entry.Position.Y);
                    WriteAsset(writer, entry.Clip.Id);
                }
                break;
            case AnimationAdditiveBlendNodeDescriptor additive:
                RequireNodeId(additive.Base, nameof(additive));
                RequireNodeId(additive.Additive, nameof(additive));
                RequireParameterId(additive.AlphaParameter, nameof(additive));
                writer.Write(additive.Base.Value);
                writer.Write(additive.Additive.Value);
                writer.Write(additive.AlphaParameter.Value);
                break;
            case AnimationLayerBlendNodeDescriptor layer:
                RequireNodeId(layer.Base, nameof(layer));
                RequireNodeId(layer.Overlay, nameof(layer));
                RequireParameterId(layer.AlphaParameter, nameof(layer));
                writer.Write(layer.Base.Value);
                writer.Write(layer.Overlay.Value);
                writer.Write(layer.AlphaParameter.Value);
                WriteMask(writer, layer.Mask);
                break;
            case AnimationStateMachineNodeDescriptor stateMachine:
                WriteStateMachine(writer, stateMachine);
                break;
            case AnimationSelectNodeDescriptor select:
                ArgumentNullException.ThrowIfNull(select.Branches);
                RequireParameterId(select.ConditionParameter, nameof(select));
                if (select.Branches.Count == 0)
                    throw new InvalidOperationException("Select requires at least one branch.");
                writer.Write(select.ConditionParameter.Value);
                writer.Write((uint)select.Branches.Count);
                foreach (var branch in select.Branches)
                {
                    RequireNodeId(branch, nameof(select));
                    writer.Write(branch.Value);
                }
                break;
            case AnimationMirrorNodeDescriptor mirror:
                RequireNodeId(mirror.Input, nameof(mirror));
                RequireAsset(mirror.MirrorMap, nameof(mirror));
                writer.Write(mirror.Input.Value);
                WriteAsset(writer, mirror.MirrorMap.Id);
                break;
            case AnimationInertializeNodeDescriptor inertialize:
                RequireNodeId(inertialize.Input, nameof(inertialize));
                writer.Write(inertialize.Input.Value);
                AnimationGraph.RequireNonNegative(inertialize.Duration, nameof(inertialize));
                writer.Write(inertialize.Duration);
                break;
            case AnimationIKTwoBoneNodeDescriptor ik:
                RequireNodeId(ik.Input, nameof(ik));
                RequireParameterId(ik.Target, nameof(ik));
                RequireParameterId(ik.Pole, nameof(ik));
                RequireParameterId(ik.Weight, nameof(ik));
                writer.Write(ik.Input.Value);
                writer.Write(ik.Root.Value);
                writer.Write(ik.Mid.Value);
                writer.Write(ik.Tip.Value);
                writer.Write(ik.Target.Value);
                writer.Write(ik.Pole.Value);
                writer.Write(ik.Weight.Value);
                break;
            case AnimationIKChainNodeDescriptor ik:
                ArgumentNullException.ThrowIfNull(ik.Chain);
                RequireNodeId(ik.Input, nameof(ik));
                RequireParameterId(ik.Target, nameof(ik));
                RequireParameterId(ik.Weight, nameof(ik));
                if (ik.Chain.Count < 2)
                    throw new InvalidOperationException("IK chain requires at least two bones.");
                writer.Write(ik.Input.Value);
                writer.Write((uint)ik.Chain.Count);
                foreach (var bone in ik.Chain)
                    writer.Write(bone.Value);
                writer.Write(ik.Target.Value);
                writer.Write(ik.Weight.Value);
                EnumGuards.ThrowIfUndefined(ik.Solver, nameof(ik));
                if (ik.MaxIterations == 0)
                    throw new InvalidOperationException("IKChain max iterations must be greater than zero.");
                AnimationGraph.RequireNonNegative(ik.ConvergenceThreshold, nameof(ik));
                writer.Write((byte)ik.Solver);
                writer.Write(ik.MaxIterations);
                writer.Write(ik.ConvergenceThreshold);
                break;
            case AnimationLookAtNodeDescriptor lookAt:
                ArgumentNullException.ThrowIfNull(lookAt.Chain);
                ArgumentNullException.ThrowIfNull(lookAt.ChainWeights);
                RequireNodeId(lookAt.Input, nameof(lookAt));
                RequireParameterId(lookAt.Target, nameof(lookAt));
                if (lookAt.Chain.Count == 0)
                    throw new InvalidOperationException("LookAt requires at least one bone.");
                if (lookAt.Chain.Count != lookAt.ChainWeights.Count)
                    throw new InvalidOperationException("LookAt chain weights must match the bone chain length.");
                writer.Write(lookAt.Input.Value);
                writer.Write((uint)lookAt.Chain.Count);
                foreach (var bone in lookAt.Chain)
                    writer.Write(bone.Value);
                writer.Write((uint)lookAt.ChainWeights.Count);
                foreach (var weight in lookAt.ChainWeights)
                {
                    AnimationGraph.RequireWeight(weight, nameof(lookAt));
                    writer.Write(weight);
                }
                AnimationGraph.RequireNonNegative(lookAt.ClampHorizontal, nameof(lookAt));
                AnimationGraph.RequireNonNegative(lookAt.ClampVertical, nameof(lookAt));
                AnimationGraph.RequireNonNegative(lookAt.Speed, nameof(lookAt));
                writer.Write(lookAt.Target.Value);
                writer.Write(lookAt.ClampHorizontal);
                writer.Write(lookAt.ClampVertical);
                writer.Write(lookAt.Speed);
                break;
            case AnimationFootPlacementNodeDescriptor foot:
                ArgumentNullException.ThrowIfNull(foot.Settings);
                RequireNodeId(foot.Input, nameof(foot));
                writer.Write(foot.Input.Value);
                writer.Write(foot.LeftFoot.Value);
                writer.Write(foot.RightFoot.Value);
                WriteBoneChain(writer, foot.LeftIkChain);
                WriteBoneChain(writer, foot.RightIkChain);
                writer.Write(foot.Hip.Value);
                AnimationGraph.RequireNonNegative(foot.Settings.RaycastHeight, nameof(foot));
                AnimationGraph.RequireNonNegative(foot.Settings.RaycastDistance, nameof(foot));
                AnimationGraph.RequireFinite(foot.Settings.FootOffset, nameof(foot));
                AnimationGraph.RequireNonNegative(foot.Settings.HipAdjustmentSpeed, nameof(foot));
                AnimationGraph.RequireNonNegative(foot.Settings.MaxCorrection, nameof(foot));
                writer.Write(foot.Settings.RaycastHeight);
                writer.Write(foot.Settings.RaycastDistance);
                writer.Write(foot.Settings.FootOffset);
                writer.Write(foot.Settings.HipAdjustmentSpeed);
                writer.Write(foot.Settings.MaxCorrection);
                break;
            case AnimationFullBodyIKNodeDescriptor fbik:
                ArgumentNullException.ThrowIfNull(fbik.Effectors);
                ArgumentNullException.ThrowIfNull(fbik.BoneSettings);
                ArgumentNullException.ThrowIfNull(fbik.Solver);
                RequireNodeId(fbik.Input, nameof(fbik));
                writer.Write(fbik.Input.Value);
                writer.Write((uint)fbik.Effectors.Count);
                foreach (var effector in fbik.Effectors)
                {
                    ArgumentNullException.ThrowIfNull(effector);
                    RequireParameterId(effector.TargetPosition, nameof(fbik));
                    RequireParameterId(effector.TargetRotation, nameof(fbik));
                    AnimationGraph.RequireWeight(effector.PositionAlpha, nameof(fbik));
                    AnimationGraph.RequireWeight(effector.RotationAlpha, nameof(fbik));
                    AnimationGraph.RequireWeight(effector.Strength, nameof(fbik));
                    if (effector.ChainDepth == 0)
                        throw new InvalidOperationException("FullBodyIK chain depth must be greater than zero.");
                    writer.Write(effector.Bone.Value);
                    writer.Write(effector.TargetPosition.Value);
                    writer.Write(effector.TargetRotation.Value);
                    writer.Write(effector.PositionAlpha);
                    writer.Write(effector.RotationAlpha);
                    writer.Write(effector.Strength);
                    writer.Write(effector.ChainDepth);
                }
                writer.Write((uint)fbik.BoneSettings.Count);
                foreach (var setting in fbik.BoneSettings)
                {
                    ArgumentNullException.ThrowIfNull(setting);
                    AnimationGraph.RequireNonNegative(setting.RotationStiffness, nameof(fbik));
                    AnimationGraph.RequireNonNegative(setting.PositionStiffness, nameof(fbik));
                    AnimationGraph.RequireFinite(setting.PreferredAngles, nameof(fbik));
                    writer.Write(setting.Bone.Value);
                    writer.Write(setting.RotationStiffness);
                    writer.Write(setting.PositionStiffness);
                    WriteVector3(writer, setting.PreferredAngles);
                    writer.Write((byte)(setting.UsePreferredAngles ? 1 : 0));
                }
                if (fbik.Solver.Iterations == 0)
                    throw new InvalidOperationException("FullBodyIK iterations must be greater than zero.");
                AnimationGraph.RequireNonNegative(fbik.Solver.MassMultiplier, nameof(fbik));
                AnimationGraph.RequireNonNegative(fbik.Solver.MaxAngle, nameof(fbik));
                AnimationGraph.RequireNonNegative(fbik.Solver.OverRelaxation, nameof(fbik));
                EnumGuards.ThrowIfUndefined(fbik.Solver.RootBehavior, nameof(fbik));
                writer.Write(fbik.Solver.Iterations);
                writer.Write(fbik.Solver.MassMultiplier);
                writer.Write((byte)(fbik.Solver.AllowStretch ? 1 : 0));
                writer.Write(fbik.Solver.MaxAngle);
                writer.Write(fbik.Solver.OverRelaxation);
                writer.Write((byte)fbik.Solver.RootBehavior);
                break;
            case AnimationMotionMatchNodeDescriptor motionMatch:
                if (motionMatch.Database.IsEmpty)
                    throw new InvalidOperationException("MotionMatch database reference must not be empty.");
                AnimationGraph.RequireNonNegative(motionMatch.PoseWeight, nameof(motionMatch));
                AnimationGraph.RequireNonNegative(motionMatch.TrajectoryWeight, nameof(motionMatch));
                if (motionMatch.QueryRate == 0)
                    throw new InvalidOperationException("MotionMatch query rate must be greater than zero.");
                AnimationGraph.RequireNonNegative(motionMatch.InertializeDuration, nameof(motionMatch));
                AnimationGraph.RequireNonNegative(motionMatch.ChangeThreshold, nameof(motionMatch));
                WriteAsset(writer, motionMatch.Database.Id);
                writer.Write(motionMatch.PoseWeight);
                writer.Write(motionMatch.TrajectoryWeight);
                writer.Write(motionMatch.QueryRate);
                writer.Write(motionMatch.InertializeDuration);
                writer.Write(motionMatch.ChangeThreshold);
                break;
            case AnimationMontageSlotNodeDescriptor montage:
                RequireSlot(montage.Slot, nameof(montage));
                RequireNodeId(montage.Source, nameof(montage));
                writer.Write(montage.Slot.Id.Value);
                writer.Write(montage.Source.Value);
                WriteMask(writer, montage.Mask);
                break;
            default:
                throw new InvalidOperationException($"Unsupported animation node descriptor '{node.GetType().Name}'.");
        }
    }

    private static void WriteStateMachine(BinaryWriter writer, AnimationStateMachineNodeDescriptor stateMachine)
    {
        ArgumentNullException.ThrowIfNull(stateMachine.States);
        ArgumentNullException.ThrowIfNull(stateMachine.Transitions);
        if (stateMachine.States.Count == 0)
            throw new InvalidOperationException("StateMachine requires at least one state.");
        var names = new HashSet<string>(StringComparer.Ordinal);
        foreach (var state in stateMachine.States)
        {
            ArgumentNullException.ThrowIfNull(state);
            if (string.Equals(state.Name, AnimationStateMachineBuilder.AnyState, StringComparison.Ordinal))
                throw new InvalidOperationException($"'{AnimationStateMachineBuilder.AnyState}' is reserved for any-state transitions.");
            ArgumentException.ThrowIfNullOrWhiteSpace(state.Name);
            RequireNodeId(state.Pose, nameof(stateMachine));
            if (!names.Add(state.Name))
                throw new InvalidOperationException($"Animation state '{state.Name}' already exists.");
            ArgumentNullException.ThrowIfNull(state.Tags);
        }

        foreach (var transition in stateMachine.Transitions)
        {
            ArgumentNullException.ThrowIfNull(transition);
            if (!string.Equals(transition.Source, AnimationStateMachineBuilder.AnyState, StringComparison.Ordinal)
                && !names.Contains(transition.Source))
                throw new InvalidOperationException($"Animation transition source state '{transition.Source}' does not exist.");
            if (!names.Contains(transition.Target))
                throw new InvalidOperationException($"Animation transition target state '{transition.Target}' does not exist.");
        }

        writer.Write((uint)stateMachine.States.Count);
        foreach (var state in stateMachine.States)
        {
            WriteString(writer, state.Name);
            writer.Write(state.Pose.Value);
            writer.Write((uint)state.Tags.Count);
            foreach (var tag in state.Tags)
                WriteString(writer, tag);
        }
        writer.Write((uint)stateMachine.Transitions.Count);
        foreach (var transition in stateMachine.Transitions)
            WriteTransition(writer, transition);
    }

    private static void RequireNodeId(AnimationNodeId id, string name)
    {
        if (id.IsEmpty)
            throw new InvalidOperationException($"{name} node handle is empty.");
    }

    private static void RequireParameterId(AnimationParameterId id, string name)
    {
        if (id.IsEmpty)
            throw new InvalidOperationException($"{name} parameter handle is empty.");
    }

    private static void RequireSlot(AnimationSlot slot, string name)
    {
        if (slot.Id.IsEmpty || string.IsNullOrWhiteSpace(slot.Name))
            throw new InvalidOperationException($"{name} slot handle is empty.");
    }

    private static void RequireAsset<T>(AssetRef<T> asset, string name) where T : Asset
    {
        if (asset.IsEmpty)
            throw new InvalidOperationException($"{name} asset reference must not be empty.");
    }

    private static void WriteTransition(BinaryWriter writer, AnimationTransitionDescriptor transition)
    {
        ArgumentNullException.ThrowIfNull(transition);
        AnimationGraph.RequireNonNegative(transition.Duration, nameof(transition));
        if (string.Equals(transition.Source, AnimationStateMachineBuilder.AnyState, StringComparison.Ordinal))
        {
            writer.Write((byte)1);
        }
        else
        {
            writer.Write((byte)0);
            WriteString(writer, transition.Source);
        }

        WriteString(writer, transition.Target);
        WriteCondition(writer, transition.Condition);
        writer.Write(transition.Duration);
        writer.Write(transition.Priority);
        writer.Write((byte)(transition.Interruptible ? 1 : 0));
    }

    private static void WriteCondition(BinaryWriter writer, AnimationConditionDescriptor condition)
    {
        ArgumentNullException.ThrowIfNull(condition);
        EnumGuards.ThrowIfUndefined(condition.Kind, nameof(condition));
        writer.Write((byte)condition.Kind);
        switch (condition.Kind)
        {
            case AnimationConditionKind.Bool:
                if (condition.Parameter.IsEmpty)
                    throw new InvalidOperationException("Animation bool condition parameter is empty.");
                writer.Write(condition.Parameter.Value);
                writer.Write((byte)(condition.BoolValue ? 1 : 0));
                break;
            case AnimationConditionKind.Float:
                if (condition.Parameter.IsEmpty)
                    throw new InvalidOperationException("Animation float condition parameter is empty.");
                EnumGuards.ThrowIfUndefined(condition.Compare, nameof(condition));
                AnimationGraph.RequireFinite(condition.FloatValue, nameof(condition));
                writer.Write(condition.Parameter.Value);
                writer.Write((byte)condition.Compare);
                writer.Write(condition.FloatValue);
                break;
            case AnimationConditionKind.Int:
                if (condition.Parameter.IsEmpty)
                    throw new InvalidOperationException("Animation int condition parameter is empty.");
                EnumGuards.ThrowIfUndefined(condition.Compare, nameof(condition));
                writer.Write(condition.Parameter.Value);
                writer.Write((byte)condition.Compare);
                writer.Write(condition.IntValue);
                break;
            case AnimationConditionKind.Trigger:
                if (condition.Parameter.IsEmpty)
                    throw new InvalidOperationException("Animation trigger condition parameter is empty.");
                writer.Write(condition.Parameter.Value);
                break;
            case AnimationConditionKind.ClipEnded:
                break;
            case AnimationConditionKind.And:
            case AnimationConditionKind.Or:
                ArgumentNullException.ThrowIfNull(condition.Children);
                writer.Write((uint)condition.Children.Count);
                foreach (var child in condition.Children)
                    WriteCondition(writer, child);
                break;
            case AnimationConditionKind.Not:
                ArgumentNullException.ThrowIfNull(condition.Children);
                if (condition.Children.Count != 1)
                    throw new InvalidOperationException("Animation Not condition must contain exactly one child.");
                WriteCondition(writer, condition.Children[0]);
                break;
            default:
                throw new InvalidOperationException($"Unknown animation condition kind '{condition.Kind}'.");
        }
    }

    private static void WriteOptionalParameter(BinaryWriter writer, AnimationParameterId? parameter)
    {
        writer.Write((byte)(parameter.HasValue ? 1 : 0));
        if (parameter.HasValue)
            writer.Write(parameter.Value.Value);
    }

    private static void WriteMask(BinaryWriter writer, AnimationBoneMask? mask)
    {
        writer.Write((byte)(mask == null ? 0 : 1));
        if (mask == null)
            return;
        AnimationGraph.RequireBoneMask(mask, nameof(mask));
        writer.Write((uint)mask.Weights.Count);
        foreach (var weight in mask.Weights)
            writer.Write(weight);
    }

    private static void WriteBoneChain(BinaryWriter writer, IReadOnlyList<BoneIndex> chain)
    {
        ArgumentNullException.ThrowIfNull(chain);
        if (chain.Count != 3)
            throw new InvalidOperationException("Foot placement IK chains must contain exactly three bones.");
        foreach (var bone in chain)
            writer.Write(bone.Value);
    }

    private static void WriteVector3(BinaryWriter writer, Vector3 value)
    {
        writer.Write(value.X);
        writer.Write(value.Y);
        writer.Write(value.Z);
    }

    private static unsafe void WriteAsset(BinaryWriter writer, AssetId id)
    {
        Span<byte> bytes = stackalloc byte[16];
        fixed (byte* ptr = bytes)
        {
            UuidConvert.ToBigEndian(id.Value, ptr);
        }
        writer.Write(bytes);
    }

    private static void WriteString(BinaryWriter writer, string value)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(value);
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(value);
        writer.Write((uint)bytes.Length);
        writer.Write(bytes);
    }
}
