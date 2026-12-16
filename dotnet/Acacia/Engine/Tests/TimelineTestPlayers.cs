using Acacia.Engine.Timeline;

namespace Acacia.Engine.Tests;

internal static class TimelineTestPlayers
{
    internal static TimelinePlayer Create(
        WrapMode wrapMode = WrapMode.Once,
        float speed = 1f,
        float initialTime = 0f,
        float weight = 1f
    )
    {
        var player = DetachedScripts.Create<TimelinePlayer>();
        player.WrapMode = wrapMode;
        player.Speed = speed;
        player.InitialTime = initialTime;
        player.Weight = weight;
        return player;
    }
}
