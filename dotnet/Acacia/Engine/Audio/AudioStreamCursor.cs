namespace Acacia.Engine.Audio;

public readonly record struct AudioStreamCursor(ulong Generation, ulong ConsumedFrames);
