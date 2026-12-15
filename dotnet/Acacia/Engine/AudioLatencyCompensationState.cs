namespace Acacia.Engine;

public enum AudioLatencyCompensationState : byte
{
    Disabled,
    Pending,
    Active,
    BudgetExceeded,
    FormatMismatch,
}
