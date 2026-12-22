namespace Acacia.Engine.Audio;

/// <summary>What a voice is worth when the mixer runs out of voices; a higher value is kept longer.</summary>
public readonly record struct AudioPriority(byte Value);
