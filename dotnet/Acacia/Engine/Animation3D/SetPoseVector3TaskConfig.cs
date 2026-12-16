#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <param name="Parameter">The parameter's name, as the target's graph declares it.</param>
/// <param name="X">The value's x.</param>
/// <param name="Y">The value's y.</param>
/// <param name="Z">The value's z.</param>
/// <param name="Target">The animator to write to.</param>
/// <param name="Scope">How long the value lasts.</param>
/// <param name="Graph">The graph whose vector3 parameters the editor offers; the task never reads it.</param>
public readonly record struct SetPoseVector3TaskConfig(
    [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Parameters, nameof(Graph), Filter = "vector3")]
        string Parameter,
    float X,
    float Y,
    float Z,
    AnimatorTarget Target = default,
    PoseParameterScope Scope = PoseParameterScope.Persist,
    AssetRef<AnimationGraphAsset> Graph = default
) : IPoseParameterConfig;
