namespace Acacia.Engine;

public readonly record struct AudioPcmStatus(ulong AvailableFrames, ulong DroppedFrames, bool Finished);
