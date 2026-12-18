namespace Acacia.Engine.Audio;

/// <summary>
/// What a trigger posted on an event instance has done so far. Pending means a post is waiting for its stinger to load
/// or for the music to resume; Error says why the last post could not start its stinger.
/// </summary>
public readonly record struct AudioMusicTriggerStatus(bool Pending, ulong? LastStartSample, string? Error);
