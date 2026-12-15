namespace Acacia.Engine;

public readonly record struct MidiAccessStatus(MidiAccessState State, bool SysExEnabled, string? LastError);
