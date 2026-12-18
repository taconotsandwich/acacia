namespace Acacia.Engine.Audio;

/// <summary>
/// The source frames <see cref="Start"/> (inclusive) to <see cref="End"/> (exclusive) a voice loops over.
/// </summary>
public readonly record struct AudioLoopRegion(ulong Start, ulong End);
