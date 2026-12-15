namespace Acacia.Engine.Timeline;

/// <summary>The one voice a playing timeline audio clip owns.</summary>
internal interface ITimelineAudioVoice
{
    void Pause();
    void Resume();
    void Stop(float fadeSeconds);
}
