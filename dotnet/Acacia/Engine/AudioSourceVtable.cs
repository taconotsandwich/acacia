namespace Acacia.Engine;

internal sealed class AudioSourceVtable
{
    internal delegate StatusCode PlayCall(
        Entity entity,
        ulong sound,
        nint options,
        nint spatializerName,
        uint spatializerLength,
        nint preset,
        nint markerPositions,
        uint markerCount,
        nint concurrency,
        nint mixMatrix,
        nint ambisonic,
        nint attenuationCurve,
        uint attenuationCurveCount,
        nint voiceId
    );

    internal readonly bool Is3D;
    internal readonly string TypeName;
    internal readonly string Label;
    internal readonly Func<Entity, byte> HasSound;
    internal readonly PlayCall Play;
    internal readonly Func<Entity, ulong, StatusCode> SetSound;
    internal readonly Func<Entity, StatusCode> ClearSound;
    internal readonly Func<Entity, uint, StatusCode> StopAll;
    internal readonly Func<Entity, StatusCode> PauseAll;
    internal readonly Func<Entity, StatusCode> ResumeAll;
    internal readonly Func<Entity, nint, StatusCode> Get;
    internal readonly Func<Entity, nint, StatusCode> Set;

    internal AudioSourceVtable(
        bool is3D,
        string typeName,
        string label,
        Func<Entity, byte> hasSound,
        PlayCall play,
        Func<Entity, ulong, StatusCode> setSound,
        Func<Entity, StatusCode> clearSound,
        Func<Entity, uint, StatusCode> stopAll,
        Func<Entity, StatusCode> pauseAll,
        Func<Entity, StatusCode> resumeAll,
        Func<Entity, nint, StatusCode> get,
        Func<Entity, nint, StatusCode> set
    )
    {
        Is3D = is3D;
        TypeName = typeName;
        Label = label;
        HasSound = hasSound;
        Play = play;
        SetSound = setSound;
        ClearSound = clearSound;
        StopAll = stopAll;
        PauseAll = pauseAll;
        ResumeAll = resumeAll;
        Get = get;
        Set = set;
    }
}
