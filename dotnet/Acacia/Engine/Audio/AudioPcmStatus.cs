namespace Acacia.Engine.Audio;

public readonly record struct AudioPcmStatus(ulong AvailableFrames, ulong DroppedFrames, bool Finished);
