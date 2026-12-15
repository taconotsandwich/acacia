namespace Acacia.Engine.Animation2D;

/// <summary>Event emitted on the frame a finite clip finishes on an <see cref="Animator2D"/>.</summary>
public readonly record struct Animator2DFinishedEvent(Node? Entity, AssetId Clip);
