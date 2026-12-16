#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <param name="Parameter">The parameter's name, as the target's graph declares it.</param>
/// <param name="BlackboardKey">The key holding the value.</param>
/// <param name="Target">The animator to write to.</param>
/// <param name="Graph">The graph whose vector3 parameters the editor offers; the task never reads it.</param>
public readonly record struct BindPoseVector3TaskConfig(
    [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Parameters, nameof(Graph), Filter = "vector3")]
        string Parameter,
    string BlackboardKey,
    AnimatorTarget Target = default,
    AssetRef<AnimationGraphAsset> Graph = default
) : IPoseParameterConfig;
