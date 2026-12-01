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

public enum AnimationNodeKind : byte
{
    Clip = 0,
    Blend = 1,
    BlendSpace1D = 2,
    BlendSpace2D = 3,
    AdditiveBlend = 4,
    LayerBlend = 5,
    PlaybackChannel = 6,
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

public readonly record struct AnimationFloat(AnimationParameterId Id, string Name);

public readonly record struct AnimationBool(AnimationParameterId Id, string Name);

public readonly record struct AnimationInt(AnimationParameterId Id, string Name);

public readonly record struct AnimationTrigger(AnimationParameterId Id, string Name);

public readonly record struct AnimationVector3(AnimationParameterId Id, string Name);

public readonly record struct AnimationSlot(AnimationSlotId Id, string Name);

public readonly record struct AnimationPose(AnimationNodeId Id);

public enum TagEventType : byte
{
    Enter = 0,
    Exit = 1,
}

public abstract record TagPayloadValue
{
    private TagPayloadValue() { }

    public sealed record Float(float Value) : TagPayloadValue;
    public sealed record Int(int Value) : TagPayloadValue;
    public sealed record Bool(bool Value) : TagPayloadValue;
    public sealed record String(string Value) : TagPayloadValue;
    public sealed record Vec3(System.Numerics.Vector3 Value) : TagPayloadValue;
    public sealed record AssetRef(AssetId Value) : TagPayloadValue;
}

public sealed record AnimationTagEvent(
    Node? Entity,
    string TagName,
    TagEventType EventType,
    IReadOnlyDictionary<string, TagPayloadValue> Payload)
{
    internal static readonly IReadOnlyDictionary<string, TagPayloadValue> EmptyPayload =
        new System.Collections.ObjectModel.ReadOnlyDictionary<string, TagPayloadValue>(
            new Dictionary<string, TagPayloadValue>());
}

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

public sealed record AnimationPlaybackChannelNodeDescriptor(
    AnimationNodeId Id,
    IReadOnlyList<AnimationStateDescriptor> States) : AnimationNodeDescriptor(Id, AnimationNodeKind.PlaybackChannel);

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
