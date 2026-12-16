#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <param name="Tag">The tag's name, as the clip declares it.</param>
/// <param name="Target">The animator to observe.</param>
/// <param name="Mode">What to do while the signal is absent.</param>
/// <param name="Graph">The graph whose tags the editor offers; the task never reads it.</param>
/// <param name="Montage">A montage whose tags the editor also offers; the task never reads it.</param>
public readonly record struct ObservePoseTagTaskConfig(
    [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Tags, nameof(Graph), nameof(Montage))] string Tag,
    AnimatorTarget Target = default,
    AnimationObservation Mode = AnimationObservation.Check,
    AssetRef<AnimationGraphAsset> Graph = default,
    AssetRef<MontageAsset> Montage = default
);
