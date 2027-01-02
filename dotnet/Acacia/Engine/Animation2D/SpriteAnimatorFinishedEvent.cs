namespace Acacia.Engine.Animation2D;

/// <summary>Event emitted on the frame a finite clip finishes on a <see cref="SpriteAnimator"/>.</summary>
public readonly record struct SpriteAnimatorFinishedEvent(Node? Entity, AssetRef<SpriteAnimationClipAsset> Clip);
