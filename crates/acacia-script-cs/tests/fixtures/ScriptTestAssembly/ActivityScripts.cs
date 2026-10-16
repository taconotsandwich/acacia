using Acacia.Engine;

namespace ScriptTestAssembly;

/// <summary>
/// The callback trace the node-activity tests read back, one <c>tag@index</c>
/// per callback with the entity index of the node it ran on, and the node
/// toggle <see cref="ActivityToggler"/> issues from its next Update.
/// </summary>
internal static class ActivityLog
{
    private static readonly List<string> Events = new();
    private static ulong _targetBits;
    private static bool? _request;

    internal static void Add(string tag, EntityRef node) =>
        Events.Add($"{tag}@{(uint)node.Inner.Bits}");

    internal static string Take()
    {
        var joined = string.Join(",", Events);
        Events.Clear();
        return joined;
    }

    internal static void Request(ulong targetBits, bool active)
    {
        _targetBits = targetBits;
        _request = active;
    }

    internal static void ApplyRequest()
    {
        if (_request is not bool active)
            return;
        _request = null;
        Node.FromEntity(new Entity { Bits = _targetBits }).Enabled = active;
    }
}

public sealed partial class ActivityToggler : AcaciaScript, IUpdate, ILateUpdate
{
    public void Update()
    {
        ActivityLog.Add("toggler.update", Entity);
        ActivityLog.ApplyRequest();
    }

    public void LateUpdate() => ActivityLog.Add("toggler.late", Entity);
}

public sealed partial class ActivityFirst : AcaciaScript, IOnEnable, IOnDisable, ILateUpdate
{
    public void OnEnable() => ActivityLog.Add("first.enable", Entity);

    public void OnDisable() => ActivityLog.Add("first.disable", Entity);

    public void LateUpdate() => ActivityLog.Add("first.late", Entity);
}

public sealed partial class ActivitySecond : AcaciaScript, IOnEnable, IOnDisable, ILateUpdate
{
    public void OnEnable() => ActivityLog.Add("second.enable", Entity);

    public void OnDisable() => ActivityLog.Add("second.disable", Entity);

    public void LateUpdate() => ActivityLog.Add("second.late", Entity);
}
