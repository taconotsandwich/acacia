namespace Acacia.Engine.Cameras;

internal delegate TState CameraCandidateState<TCandidate, TState>(
    in TCandidate candidate,
    int index,
    out int priority,
    out ulong entityIndex
);
