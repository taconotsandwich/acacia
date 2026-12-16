#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>The runtime status of a single behavior-tree node instance, captured for debugging.</summary>
internal readonly struct BtNodeStatus
{
    /// <summary>Initializes a new instance of the <see cref="BtNodeStatus"/> struct.</summary>
    public BtNodeStatus(string path, BtNodeKind kind, LayerStatus status)
    {
        BehaviorGuards.RequireName(path, nameof(path));
        BehaviorGuards.RequireBtNodeKind(kind, nameof(kind));
        BehaviorGuards.RequireLayerStatus(status, nameof(status));
        Path = path;
        Kind = kind;
        Status = status;
    }

    /// <summary>Gets a slash-delimited path identifying the node within its region (e.g. <c>"0/1"</c>).</summary>
    public string Path { get; }

    /// <summary>Gets the node kind.</summary>
    public BtNodeKind Kind { get; }

    /// <summary>Gets the node's last-reported status.</summary>
    public LayerStatus Status { get; }
}
