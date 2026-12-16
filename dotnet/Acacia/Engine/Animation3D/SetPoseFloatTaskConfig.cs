#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <param name="Parameter">The parameter's name, as the target's graph declares it.</param>
/// <param name="Value">The value to write.</param>
/// <param name="Target">The animator to write to.</param>
/// <param name="Scope">How long the value lasts.</param>
/// <param name="Graph">The graph whose float parameters the editor offers; the task never reads it.</param>
public readonly record struct SetPoseFloatTaskConfig(
    [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Parameters, nameof(Graph), Filter = "float")]
        string Parameter,
    float Value,
    AnimatorTarget Target = default,
    PoseParameterScope Scope = PoseParameterScope.Persist,
    AssetRef<AnimationGraphAsset> Graph = default
) : IPoseParameterConfig;
