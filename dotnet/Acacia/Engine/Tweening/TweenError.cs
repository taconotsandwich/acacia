namespace Acacia.Engine.Tweening;

public enum TweenError : byte
{
    InvalidTime = (byte)FfiTweenError.InvalidTime,
    InvalidValue = (byte)FfiTweenError.InvalidValue,
    TypeMismatch = (byte)FfiTweenError.TypeMismatch,
    InvalidComposition = (byte)FfiTweenError.InvalidComposition,
    MissingBinding = (byte)FfiTweenError.MissingBinding,
    CapacityExceeded = (byte)FfiTweenError.CapacityExceeded,
    InvalidHandle = (byte)FfiTweenError.InvalidHandle,
    ConflictingTarget = (byte)FfiTweenError.ConflictingTarget,
    SessionResetInProgress = (byte)FfiTweenError.SessionResetInProgress,
    InitializationMismatch = (byte)FfiTweenError.InitializationMismatch,
    Allocation = (byte)FfiTweenError.Allocation,
}
