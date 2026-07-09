namespace Acacia.Engine.Timeline;

/// <summary>
/// Method-call clip: at <see cref="TimelineClip.StartTime"/> the binder fires the named
/// <c>void</c> method on the named component of the target entity. Duration is always zero.
/// </summary>
/// <remarks>
/// Spec: the design notes section 4.3.
/// </remarks>
public sealed class TimelineMethodCallClip : TimelineClip
{
    /// <summary>Component type name to look up on the target entity at fire time.</summary>
    public string ComponentTypeName { get; }

    /// <summary>Name of the parameterless void method to invoke on that component.</summary>
    public string MethodName { get; }

    /// <summary>Construct a method-call clip at a fire time.</summary>
    public TimelineMethodCallClip(TimelineClipId id, float startTime, string componentTypeName, string methodName)
        : base(id, startTime, 0f)
    {
        ArgumentException.ThrowIfNullOrEmpty(componentTypeName);
        ArgumentException.ThrowIfNullOrEmpty(methodName);
        ComponentTypeName = componentTypeName;
        MethodName = methodName;
    }
}
