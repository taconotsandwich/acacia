#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <param name="Slot">The slot's name, as the graph declares it.</param>
/// <param name="Target">The animator to observe.</param>
/// <param name="Mode">What to do while the signal is absent.</param>
/// <param name="Graph">The graph whose slots the editor offers; the task never reads it.</param>
/// <param name="Montage">A montage whose slot the editor also offers; the task never reads it.</param>
public readonly record struct ObserveMontageSlotTaskConfig(
    [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Slots, nameof(Graph), nameof(Montage))] string Slot,
    AnimatorTarget Target = default,
    AnimationObservation Mode = AnimationObservation.Check,
    AssetRef<AnimationGraphAsset> Graph = default,
    AssetRef<MontageAsset> Montage = default
);
