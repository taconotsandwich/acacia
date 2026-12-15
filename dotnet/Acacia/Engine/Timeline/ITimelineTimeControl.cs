
namespace Acacia.Engine.Timeline;

/// <summary>Minimal time-control contract for timeline-driven objects.</summary>
public interface ITimelineTimeControl
{
    void SetTime(float time);
    void Play();
    void Pause();
    void Stop();
}
