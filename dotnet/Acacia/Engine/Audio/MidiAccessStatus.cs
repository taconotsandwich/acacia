namespace Acacia.Engine.Audio;

public readonly record struct MidiAccessStatus(MidiAccessState State, bool SysExEnabled, string? LastError);
