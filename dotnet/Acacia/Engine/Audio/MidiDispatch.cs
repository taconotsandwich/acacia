namespace Acacia.Engine.Audio;

public sealed record MidiDispatch(MidiScheduleId Id, ulong ScheduledSample, ulong ActualSample, MidiMessage Message);
