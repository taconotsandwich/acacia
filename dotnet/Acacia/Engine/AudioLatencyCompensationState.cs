namespace Acacia.Engine;

internal enum AudioLatencyCompensationState : byte
{
    Disabled,
    Pending,
    Active,
    BudgetExceeded,
    FormatMismatch,
}
