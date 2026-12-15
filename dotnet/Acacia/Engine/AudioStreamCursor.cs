namespace Acacia.Engine;

public readonly record struct AudioStreamCursor(ulong Generation, ulong ConsumedFrames);
