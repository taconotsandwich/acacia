namespace Acacia.Engine.Audio;

public readonly record struct AudioCue(uint Id, ulong Frame, string Label, string Note);
