namespace Acacia.Engine.Audio;

/// <summary>
/// Frames captured and consumed at CaptureSampleRate, and the output clock sample of the last capture.
/// </summary>
public readonly record struct AudioInputPosition(ulong Captured, ulong Consumed, ulong DspSample);
