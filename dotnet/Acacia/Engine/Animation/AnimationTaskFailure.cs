#nullable enable

namespace Acacia.Engine.Animation;

/// <summary>An animation task's explicit failure, retained on the blackboard.</summary>
public readonly record struct AnimationTaskFailure(AnimationTaskFailureKind Kind, string Task, string Message);
