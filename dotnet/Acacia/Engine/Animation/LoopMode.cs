namespace Acacia.Engine.Animation;

/// <summary>What a playback does when it reaches its end.</summary>
public enum LoopMode : byte
{
    /// <summary>Play once and end there.</summary>
    Once = 0,

    /// <summary>Start again from the beginning.</summary>
    Loop = 1,

    /// <summary>Turn around at each end.</summary>
    PingPong = 2,
}
