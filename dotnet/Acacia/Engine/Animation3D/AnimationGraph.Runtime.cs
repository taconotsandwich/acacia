#nullable enable
using System.Numerics;

namespace Acacia.Engine.Animation3D;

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

    public AnimationPose Clip(AnimationClipSource clip, AnimationFloat? speed = null)
    {
        clip.Validate(nameof(clip));
        if (speed.HasValue)
            RequireParameter(speed.Value.Id, nameof(speed));
        return AddNode(new AnimationClipNodeDescriptor(NextNode(), clip, speed?.Id));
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
        float convergenceThreshold = 0.001f,
        AnimationVector3? pole = null,
        float softReach = 0f)
    {
        ArgumentNullException.ThrowIfNull(chain);
        RequirePose(input, nameof(input));
        RequireParameter(target.Id, nameof(target));
        if (pole.HasValue)
            RequireParameter(pole.Value.Id, nameof(pole));
        RequireParameter(weight.Id, nameof(weight));
        EnumGuards.ThrowIfUndefined(solver, nameof(solver));
        if (chain.Count < 2)
            throw new ArgumentException("IK chain requires at least two bones.", nameof(chain));
        if (maxIterations == 0)
            throw new ArgumentOutOfRangeException(nameof(maxIterations), maxIterations, "IK max iterations must be greater than zero.");
        RequireNonNegative(convergenceThreshold, nameof(convergenceThreshold));
        RequireWeight(softReach, nameof(softReach));
        return AddNode(new AnimationIKChainNodeDescriptor(
            NextNode(),
            input.Id,
            chain.ToArray(),
            target.Id,
            pole?.Id,
            weight.Id,
            solver,
            maxIterations,
            convergenceThreshold,
            softReach));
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
        float changeThreshold = 0.1f,
        bool asyncQueries = false,
        AnimationVector3? desiredVelocity = null,
        AnimationVector3? desiredFacing = null,
        float steeringHalfLife = 0.35f)
    {
        RequireAsset(database, nameof(database));
        RequireNonNegative(poseWeight, nameof(poseWeight));
        RequireNonNegative(trajectoryWeight, nameof(trajectoryWeight));
        if (queryRate == 0)
            throw new ArgumentOutOfRangeException(nameof(queryRate), queryRate, "MotionMatch query rate must be greater than zero.");
        RequireNonNegative(inertializeDuration, nameof(inertializeDuration));
        RequireNonNegative(changeThreshold, nameof(changeThreshold));
        if (desiredVelocity.HasValue)
            RequireParameter(desiredVelocity.Value.Id, nameof(desiredVelocity));
        if (desiredFacing.HasValue)
            RequireParameter(desiredFacing.Value.Id, nameof(desiredFacing));
        RequirePositive(steeringHalfLife, nameof(steeringHalfLife));
        return AddNode(new AnimationMotionMatchNodeDescriptor(
            NextNode(),
            database,
            poseWeight,
            trajectoryWeight,
            queryRate,
            inertializeDuration,
            changeThreshold,
            asyncQueries,
            desiredVelocity?.Id,
            desiredFacing?.Id,
            steeringHalfLife));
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
        AnimationNodeId? id,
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
        return AddNode(new AnimationStateMachineNodeDescriptor(id ?? NextNode(), states.ToArray(), transitions.ToArray()));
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

    internal AnimationNodeId NextNode() => new(_nextNodeId++);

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

    internal static void RequirePositive(float value, string name)
    {
        RequireFinite(value, name);
        if (value <= 0f)
            throw new ArgumentOutOfRangeException(name, value, "Value must be greater than zero.");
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

    internal static void RequireAxisLimit(AnimationAxisLimit limit, string name)
    {
        EnumGuards.ThrowIfUndefined(limit.Kind, name);
        if (limit.Kind != AnimationAxisLimitKind.Limited)
            return;

        RequireFinite(limit.MinDegrees, name);
        RequireFinite(limit.MaxDegrees, name);
        if (limit.MinDegrees > limit.MaxDegrees)
            throw new ArgumentOutOfRangeException(name, limit, "Axis limit minimum must not exceed its maximum.");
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
        RequireAxisLimit(setting.XLimit, name);
        RequireAxisLimit(setting.YLimit, name);
        RequireAxisLimit(setting.ZLimit, name);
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
