#nullable enable

using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>How long a parameter written by a task lasts.</summary>
public enum PoseParameterScope
{
    /// <summary>The value stays; the task succeeds once it is written.</summary>
    Persist,

    /// <summary>The value overrides until the task ends, and the task runs until something ends it.</summary>
    WhileRunning,
}

/// <summary>What every parameter task's configuration has in common.</summary>
public interface IPoseParameterConfig
{
    /// <summary>Gets the parameter's name, as the target's graph declares it.</summary>
    string Parameter { get; }

    /// <summary>Gets the animator to write to.</summary>
    AnimatorTarget Target { get; }
}

/// <summary>
/// A task writing one parameter. The animator keys parameters by declared name and compiled graphs
/// keep no parameter ids, so the name is the parameter's identity. The check against the graph happens
/// here because writes under deferred commands queue without validation.
/// </summary>
public abstract class PoseParameterTask<TConfig> : BehaviorTask<TConfig>
    where TConfig : struct, IPoseParameterConfig
{
    private Animator3D? _animator;
    private bool _checked;
    private PlaybackOwner _override;

    private protected abstract string TaskId { get; }

    private protected abstract AnimationParameterKind Kind { get; }

    /// <summary>Find the animator and check the parameter, once per activation.</summary>
    /// <returns>Null when ready to write, otherwise the status to return.</returns>
    private protected LayerStatus? Prepare(BehaviorTaskContext context, out Animator3D animator)
    {
        animator = _animator!;
        if (_checked)
            return null;

        TConfig config = Configuration;
        if (!PoseTasks.TryResolve(context, config.Target, TaskId, out animator))
            return LayerStatus.Failure;
        _animator = animator;

        switch (animator.FindParameter(config.Parameter, out AnimationParameterKind kind))
        {
            case PoseParameterLookup.GraphPending:
                return LayerStatus.Running;
            case PoseParameterLookup.Unknown:
                return AnimationTasks.Fail(context, TaskId, AnimationTaskFailureKind.UnknownParameter, $"The graph declares no parameter '{config.Parameter}'.");
        }

        if (kind != Kind)
            return AnimationTasks.Fail(context, TaskId, AnimationTaskFailureKind.IncompatibleParameter, $"Parameter '{config.Parameter}' is a {kind}, not a {Kind}.");

        _checked = true;
        return null;
    }

    private protected PlaybackOwner OverrideOwner()
    {
        if (_override == PlaybackOwner.None)
            _override = AnimationTasks.NewOwner();
        return _override;
    }

    protected override void Exit(BehaviorTaskContext context, ExitCause cause)
    {
        if (_override != PlaybackOwner.None)
            _animator!.ReleaseOwner(_override);
    }
}

/// <summary>A task writing a configured value to one parameter.</summary>
public abstract class SetPoseParameterTask<TConfig> : PoseParameterTask<TConfig>
    where TConfig : struct, IPoseParameterConfig
{
    private bool _overriding;

    private protected abstract PoseParameterScope Scope { get; }

    private protected abstract void Write(Animator3D animator);

    private protected abstract void Write(Animator3D animator, PlaybackOwner owner);

    protected sealed override LayerStatus Tick(BehaviorTaskContext context)
    {
        if (_overriding)
            return LayerStatus.Running;
        if (Prepare(context, out Animator3D animator) is { } status)
            return status;
        try
        {
            if (Scope == PoseParameterScope.Persist)
            {
                Write(animator);
                return LayerStatus.Success;
            }

            Write(animator, OverrideOwner());
            _overriding = true;
            return LayerStatus.Running;
        }
        catch (Exception exception) when (AnimationTasks.IsRefusal(exception))
        {
            return AnimationTasks.Refused(context, TaskId, exception);
        }
    }
}

/// <summary>A task overriding one parameter with a blackboard value on every tick, until it ends.</summary>
public abstract class BindPoseParameterTask<TConfig, TValue> : PoseParameterTask<TConfig>
    where TConfig : struct, IPoseParameterConfig
{
    private protected abstract string BlackboardKey { get; }

    private protected abstract void Write(Animator3D animator, PlaybackOwner owner, TValue value);

    protected sealed override LayerStatus Tick(BehaviorTaskContext context)
    {
        if (Prepare(context, out Animator3D animator) is { } status)
            return status;
        if (!context.Blackboard.TryGet(BlackboardKey, out TValue value))
            return AnimationTasks.Fail(context, TaskId, AnimationTaskFailureKind.MissingBlackboardValue, $"The blackboard has no {typeof(TValue).Name} under '{BlackboardKey}'.");
        try
        {
            Write(animator, OverrideOwner(), value);
            return LayerStatus.Running;
        }
        catch (Exception exception) when (AnimationTasks.IsRefusal(exception))
        {
            return AnimationTasks.Refused(context, TaskId, exception);
        }
    }
}

/// <summary>Sets a float parameter.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Sets a float parameter on an Animator3D.")]
public sealed class SetPoseFloatTask : SetPoseParameterTask<SetPoseFloatTask.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.set-float";

    /// <param name="Parameter">The parameter's name, as the target's graph declares it.</param>
    /// <param name="Value">The value to write.</param>
    /// <param name="Target">The animator to write to.</param>
    /// <param name="Scope">How long the value lasts.</param>
    /// <param name="Graph">The graph whose float parameters the editor offers; the task never reads it.</param>
    public readonly record struct Config(
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Parameters, nameof(Graph), Filter = "float")]
        string Parameter,
        float Value,
        AnimatorTarget Target = default,
        PoseParameterScope Scope = PoseParameterScope.Persist,
        AssetRef<AnimationGraphAsset> Graph = default) : IPoseParameterConfig;

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Float;

    private protected override PoseParameterScope Scope => Configuration.Scope;

    private protected override void Write(Animator3D animator)
    {
        AnimationGraph.RequireFinite(Configuration.Value, nameof(Config.Value));
        animator.SetFloatByName(Configuration.Parameter, Configuration.Value);
    }

    private protected override void Write(Animator3D animator, PlaybackOwner owner) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, Configuration.Value);
}

/// <summary>Sets a bool parameter.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Sets a bool parameter on an Animator3D.")]
public sealed class SetPoseBoolTask : SetPoseParameterTask<SetPoseBoolTask.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.set-bool";

    /// <param name="Parameter">The parameter's name, as the target's graph declares it.</param>
    /// <param name="Value">The value to write.</param>
    /// <param name="Target">The animator to write to.</param>
    /// <param name="Scope">How long the value lasts.</param>
    /// <param name="Graph">The graph whose bool parameters the editor offers; the task never reads it.</param>
    public readonly record struct Config(
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Parameters, nameof(Graph), Filter = "bool")]
        string Parameter,
        bool Value,
        AnimatorTarget Target = default,
        PoseParameterScope Scope = PoseParameterScope.Persist,
        AssetRef<AnimationGraphAsset> Graph = default) : IPoseParameterConfig;

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Bool;

    private protected override PoseParameterScope Scope => Configuration.Scope;

    private protected override void Write(Animator3D animator) =>
        animator.SetBoolByName(Configuration.Parameter, Configuration.Value);

    private protected override void Write(Animator3D animator, PlaybackOwner owner) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, Configuration.Value);
}

/// <summary>Sets an int parameter.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Sets an int parameter on an Animator3D.")]
public sealed class SetPoseIntTask : SetPoseParameterTask<SetPoseIntTask.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.set-int";

    /// <param name="Parameter">The parameter's name, as the target's graph declares it.</param>
    /// <param name="Value">The value to write.</param>
    /// <param name="Target">The animator to write to.</param>
    /// <param name="Scope">How long the value lasts.</param>
    /// <param name="Graph">The graph whose int parameters the editor offers; the task never reads it.</param>
    public readonly record struct Config(
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Parameters, nameof(Graph), Filter = "int")]
        string Parameter,
        int Value,
        AnimatorTarget Target = default,
        PoseParameterScope Scope = PoseParameterScope.Persist,
        AssetRef<AnimationGraphAsset> Graph = default) : IPoseParameterConfig;

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Int;

    private protected override PoseParameterScope Scope => Configuration.Scope;

    private protected override void Write(Animator3D animator) =>
        animator.SetIntByName(Configuration.Parameter, Configuration.Value);

    private protected override void Write(Animator3D animator, PlaybackOwner owner) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, Configuration.Value);
}

/// <summary>Sets a vector parameter.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Sets a vector parameter on an Animator3D.")]
public sealed class SetPoseVector3Task : SetPoseParameterTask<SetPoseVector3Task.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.set-vector3";

    /// <param name="Parameter">The parameter's name, as the target's graph declares it.</param>
    /// <param name="X">The value's x.</param>
    /// <param name="Y">The value's y.</param>
    /// <param name="Z">The value's z.</param>
    /// <param name="Target">The animator to write to.</param>
    /// <param name="Scope">How long the value lasts.</param>
    /// <param name="Graph">The graph whose vector3 parameters the editor offers; the task never reads it.</param>
    public readonly record struct Config(
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Parameters, nameof(Graph), Filter = "vector3")]
        string Parameter,
        float X,
        float Y,
        float Z,
        AnimatorTarget Target = default,
        PoseParameterScope Scope = PoseParameterScope.Persist,
        AssetRef<AnimationGraphAsset> Graph = default) : IPoseParameterConfig;

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Vector3;

    private protected override PoseParameterScope Scope => Configuration.Scope;

    private Vector3 Value => new(Configuration.X, Configuration.Y, Configuration.Z);

    private protected override void Write(Animator3D animator)
    {
        AnimationGraph.RequireFinite(Value, nameof(Value));
        animator.SetVector3ByName(Configuration.Parameter, Value);
    }

    private protected override void Write(Animator3D animator, PlaybackOwner owner) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, Value);
}

/// <summary>Fires a trigger parameter.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Fires a trigger parameter on an Animator3D.")]
public sealed class FirePoseTriggerTask : PoseParameterTask<FirePoseTriggerTask.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.fire-trigger";

    /// <param name="Parameter">The parameter's name, as the target's graph declares it.</param>
    /// <param name="Target">The animator to write to.</param>
    /// <param name="Graph">The graph whose trigger parameters the editor offers; the task never reads it.</param>
    public readonly record struct Config(
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Parameters, nameof(Graph), Filter = "trigger")]
        string Parameter,
        AnimatorTarget Target = default,
        AssetRef<AnimationGraphAsset> Graph = default) : IPoseParameterConfig;

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Trigger;

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        if (Prepare(context, out Animator3D animator) is { } status)
            return status;
        try
        {
            animator.SetTriggerByName(Configuration.Parameter);
            return LayerStatus.Success;
        }
        catch (Exception exception) when (AnimationTasks.IsRefusal(exception))
        {
            return AnimationTasks.Refused(context, Id, exception);
        }
    }
}

/// <summary>Overrides a float parameter with a blackboard value until the task ends.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Binds a float parameter to a blackboard value.")]
public sealed class BindPoseFloatTask : BindPoseParameterTask<BindPoseFloatTask.Config, float>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.bind-float";

    /// <param name="Parameter">The parameter's name, as the target's graph declares it.</param>
    /// <param name="BlackboardKey">The key holding the value.</param>
    /// <param name="Target">The animator to write to.</param>
    /// <param name="Graph">The graph whose float parameters the editor offers; the task never reads it.</param>
    public readonly record struct Config(
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Parameters, nameof(Graph), Filter = "float")]
        string Parameter,
        string BlackboardKey,
        AnimatorTarget Target = default,
        AssetRef<AnimationGraphAsset> Graph = default) : IPoseParameterConfig;

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Float;

    private protected override string BlackboardKey => Configuration.BlackboardKey;

    private protected override void Write(Animator3D animator, PlaybackOwner owner, float value) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, value);
}

/// <summary>Overrides a bool parameter with a blackboard value until the task ends.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Binds a bool parameter to a blackboard value.")]
public sealed class BindPoseBoolTask : BindPoseParameterTask<BindPoseBoolTask.Config, bool>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.bind-bool";

    /// <param name="Parameter">The parameter's name, as the target's graph declares it.</param>
    /// <param name="BlackboardKey">The key holding the value.</param>
    /// <param name="Target">The animator to write to.</param>
    /// <param name="Graph">The graph whose bool parameters the editor offers; the task never reads it.</param>
    public readonly record struct Config(
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Parameters, nameof(Graph), Filter = "bool")]
        string Parameter,
        string BlackboardKey,
        AnimatorTarget Target = default,
        AssetRef<AnimationGraphAsset> Graph = default) : IPoseParameterConfig;

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Bool;

    private protected override string BlackboardKey => Configuration.BlackboardKey;

    private protected override void Write(Animator3D animator, PlaybackOwner owner, bool value) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, value);
}

/// <summary>Overrides an int parameter with a blackboard value until the task ends.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Binds an int parameter to a blackboard value.")]
public sealed class BindPoseIntTask : BindPoseParameterTask<BindPoseIntTask.Config, int>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.bind-int";

    /// <param name="Parameter">The parameter's name, as the target's graph declares it.</param>
    /// <param name="BlackboardKey">The key holding the value.</param>
    /// <param name="Target">The animator to write to.</param>
    /// <param name="Graph">The graph whose int parameters the editor offers; the task never reads it.</param>
    public readonly record struct Config(
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Parameters, nameof(Graph), Filter = "int")]
        string Parameter,
        string BlackboardKey,
        AnimatorTarget Target = default,
        AssetRef<AnimationGraphAsset> Graph = default) : IPoseParameterConfig;

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Int;

    private protected override string BlackboardKey => Configuration.BlackboardKey;

    private protected override void Write(Animator3D animator, PlaybackOwner owner, int value) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, value);
}

/// <summary>Overrides a vector parameter with a blackboard value until the task ends.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Binds a vector parameter to a blackboard value.")]
public sealed class BindPoseVector3Task : BindPoseParameterTask<BindPoseVector3Task.Config, Vector3>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.bind-vector3";

    /// <param name="Parameter">The parameter's name, as the target's graph declares it.</param>
    /// <param name="BlackboardKey">The key holding the value.</param>
    /// <param name="Target">The animator to write to.</param>
    /// <param name="Graph">The graph whose vector3 parameters the editor offers; the task never reads it.</param>
    public readonly record struct Config(
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Parameters, nameof(Graph), Filter = "vector3")]
        string Parameter,
        string BlackboardKey,
        AnimatorTarget Target = default,
        AssetRef<AnimationGraphAsset> Graph = default) : IPoseParameterConfig;

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Vector3;

    private protected override string BlackboardKey => Configuration.BlackboardKey;

    private protected override void Write(Animator3D animator, PlaybackOwner owner, Vector3 value) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, value);
}
