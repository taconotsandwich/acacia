namespace Acacia.Engine.Audio;

/// <summary>A marker the voice's playback crossed: the marker's index and the DSP sample it played at.</summary>
public readonly record struct AudioVoiceMarker(uint Index, ulong DspSample);
