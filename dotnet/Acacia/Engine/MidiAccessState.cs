namespace Acacia.Engine;

public enum MidiAccessState : byte
{
    Unsupported,
    Undetermined,
    Pending,
    Granted,
    Denied,
    Failed,
}
