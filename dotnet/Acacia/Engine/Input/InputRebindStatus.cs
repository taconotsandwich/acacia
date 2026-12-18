namespace Acacia.Engine.Input;

public enum InputRebindStatus : byte
{
    Listening,
    Completed,
    Canceled,
    TimedOut,
    Rejected,
}
