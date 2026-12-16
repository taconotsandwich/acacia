namespace Acacia.Engine.Tweening;

public enum TweenOutcome : byte
{
    Completed,
    Killed,
    Canceled,
    Replaced,
    TargetDestroyed,
    BindingInvalidated,
    SessionReset,
    ConflictRejected,
}
