using System.Numerics;
using Acacia.Engine;

namespace ScriptTestAssembly;

/// <summary>
/// Reads world poses after the writes and reparents that change them, and places
/// created and cloned nodes under a parent, all inside one callback, then reads
/// the poses again in the late update of the same frame. The first child of its
/// node is the descendant whose world pose follows the node; the nodes it places
/// come after that child, and under "Parent 2D".
/// </summary>
public partial class WorldPoseProbeScript : AcaciaScript3D, IUpdate, ILateUpdate
{
    /// <summary>The world positions read, or null until the callback finishes.</summary>
    public static Vector3[]? Observed;

    /// <summary>The world positions the late update read, or null until it finishes.</summary>
    public static Vector3[]? ObservedLate;

    public void Update()
    {
        var child = Node.Children[0].Require<Transform3D>();
        _ = Transform3D.WorldPosition;
        _ = child.WorldPosition;
        Transform3D.WorldPosition = new Vector3(3f, 4f, 5f);
        var own = Transform3D.WorldPosition;
        var followed = child.WorldPosition;

        var template3D = (Node3D)World.FindByName("Template 3D")!;
        var in3D = new SpawnOptions
        {
            Parent = Node,
            Placement = new NodePose3D(new Vector3(7f, 8f, 9f), Quaternion.Identity, new Vector3(2f, 3f, 4f)),
        };
        template3D.Clone(in3D);
        World.CreateNode(NodeDimension.D3, in3D);

        var in2D = new SpawnOptions
        {
            Parent = World.FindByName("Parent 2D"),
            Placement = new NodePose2D(new Vector2(7f, 8f), 0.5f, new Vector2(2f, 3f)),
        };
        World.FindByName("Template 2D")!.Clone(in2D);
        World.CreateNode(NodeDimension.D2, in2D);

        _ = template3D.Transform3D.WorldPosition;
        template3D.Reparent(Node, ReparentMode.KeepLocalPose);
        Observed = [own, followed, template3D.Transform3D.WorldPosition];
    }

    public void LateUpdate()
    {
        var placed2D = World.FindByName("Parent 2D")!.Children[0].Require<Transform2D>().WorldPosition;
        ObservedLate =
        [
            Transform3D.WorldPosition,
            Node.Children[0].Require<Transform3D>().WorldPosition,
            World.FindByName("Template 3D")!.Require<Transform3D>().WorldPosition,
            new Vector3(placed2D, 0f),
        ];
    }
}
