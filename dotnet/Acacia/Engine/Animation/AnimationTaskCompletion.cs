#nullable enable

namespace Acacia.Engine.Animation;

/// <summary>How long a task that starts a playback stays running.</summary>
public enum AnimationTaskCompletion
{
    /// <summary>Until the playback ends. A task that ends first stops and releases it.</summary>
    WhenFinished,

    /// <summary>
    /// Until the playback has started. It then outlives the task, held under the task's key until
    /// something replaces it, stops it, or waits for it to end.
    /// </summary>
    WhenStarted,
}
