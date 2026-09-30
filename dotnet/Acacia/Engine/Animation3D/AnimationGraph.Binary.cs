#nullable enable
using System.Text;
using System.Numerics;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Animation3D;

internal static class AnimationGraphBinary
{
    private static readonly byte[] Magic = Encoding.ASCII.GetBytes("ACAG");
    private const ushort BinaryV1 = 1;

    internal static byte[] Write(AnimationGraphDescriptor descriptor)
    {
        ArgumentNullException.ThrowIfNull(descriptor);
        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream, RuntimeReferenceGuards.StrictUtf8, leaveOpen: true);

        writer.Write(Magic);
        writer.Write(BinaryV1);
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

    private static void WriteClipSource(BinaryWriter writer, AnimationClipSource source)
    {
        source.Validate(nameof(source));
        WriteAsset(writer, source.Clip.Id);
        writer.Write(source.RetargetMap.HasValue);
        if (source.RetargetMap is { } map)
            WriteAsset(writer, map.Id);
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
            case AnimationClipNodeDescriptor3D clip:
                WriteClipSource(writer, clip.Clip);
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
                    writer.Write(entry.Position);
                    WriteClipSource(writer, entry.Clip);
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
                    writer.Write(entry.Position.X);
                    writer.Write(entry.Position.Y);
                    WriteClipSource(writer, entry.Clip);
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
                WriteOptionalParameter(writer, ik.Pole);
                writer.Write(ik.Weight.Value);
                EnumGuards.ThrowIfUndefined(ik.Solver, nameof(ik));
                if (ik.MaxIterations == 0)
                    throw new InvalidOperationException("IKChain max iterations must be greater than zero.");
                AnimationGraph.RequireNonNegative(ik.ConvergenceThreshold, nameof(ik));
                AnimationGraph.RequireWeight(ik.SoftReach, nameof(ik));
                writer.Write((byte)ik.Solver);
                writer.Write(ik.MaxIterations);
                writer.Write(ik.ConvergenceThreshold);
                writer.Write(ik.SoftReach);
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
                    AnimationGraph.RequireAxisLimit(setting.XLimit, nameof(fbik));
                    AnimationGraph.RequireAxisLimit(setting.YLimit, nameof(fbik));
                    AnimationGraph.RequireAxisLimit(setting.ZLimit, nameof(fbik));
                    writer.Write(setting.Bone.Value);
                    writer.Write(setting.RotationStiffness);
                    writer.Write(setting.PositionStiffness);
                    WriteVector3(writer, setting.PreferredAngles);
                    writer.Write((byte)(setting.UsePreferredAngles ? 1 : 0));
                    WriteAxisLimit(writer, setting.XLimit);
                    WriteAxisLimit(writer, setting.YLimit);
                    WriteAxisLimit(writer, setting.ZLimit);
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
                AnimationGraph.RequirePositive(motionMatch.SteeringHalfLife, nameof(motionMatch));
                WriteAsset(writer, motionMatch.Database.Id);
                writer.Write(motionMatch.PoseWeight);
                writer.Write(motionMatch.TrajectoryWeight);
                writer.Write(motionMatch.QueryRate);
                writer.Write(motionMatch.InertializeDuration);
                writer.Write(motionMatch.ChangeThreshold);
                writer.Write((byte)(motionMatch.AsyncQueries ? 1 : 0));
                WriteOptionalParameter(writer, motionMatch.DesiredVelocity);
                WriteOptionalParameter(writer, motionMatch.DesiredFacing);
                writer.Write(motionMatch.SteeringHalfLife);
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

    private static void WriteAxisLimit(BinaryWriter writer, AnimationAxisLimit limit)
    {
        writer.Write((byte)limit.Kind);
        if (limit.Kind != AnimationAxisLimitKind.Limited)
            return;
        writer.Write(limit.MinDegrees);
        writer.Write(limit.MaxDegrees);
    }

    private static void WriteAsset(BinaryWriter writer, AssetId id)
    {
        Span<byte> bytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(id.Value, bytes);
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
