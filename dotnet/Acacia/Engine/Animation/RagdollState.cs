#nullable enable
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D

namespace Acacia.Engine.Animation;

public readonly record struct RagdollState(RagdollPhase Phase, float Weight, bool OwnsRootMotion);
#endif
