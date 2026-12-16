namespace Acacia.Engine;

public enum InputRebindStatus : byte
{
    Listening,
    Completed,
    Canceled,
    TimedOut,
    Rejected,
}
