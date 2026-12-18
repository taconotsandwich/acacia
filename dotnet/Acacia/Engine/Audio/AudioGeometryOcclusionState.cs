namespace Acacia.Engine.Audio;

public readonly record struct AudioGeometryOcclusionState(
    AudioGeometryOcclusion Options,
    AudioGeometryOcclusionStatus Status,
    byte CheckedListeners,
    byte BlockedListeners
);
