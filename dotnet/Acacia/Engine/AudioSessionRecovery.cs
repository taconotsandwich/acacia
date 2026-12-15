namespace Acacia.Engine;

public enum AudioSessionRecovery : byte
{
    NotAttempted = 0,
    Pending = 1,
    Succeeded = 2,
    Failed = 3,
}
