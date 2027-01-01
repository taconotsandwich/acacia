using System.Numerics;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class NodePoseMatrixTests
{
    [Fact]
    public void Pose2D_ScalesThenRotatesThenMoves()
    {
        var pose = new NodePose2D(new Vector2(10f, 20f), MathF.PI / 2f, new Vector2(2f, 3f));
        Vector2 moved = Vector2.Transform(Vector2.UnitX, pose.ToMatrix());
        Assert.True(Vector2.Distance(new Vector2(10f, 22f), moved) < 1e-5f, $"{moved}");
        Assert.Equal(Matrix3x2.Identity, NodePose2D.Identity.ToMatrix());
    }

    [Fact]
    public void Pose3D_ScalesThenRotatesThenMovesAndReadsBack()
    {
        Quaternion quarter = Quaternion.CreateFromAxisAngle(Vector3.UnitZ, MathF.PI / 2f);
        var pose = new NodePose3D(new Vector3(10f, 20f, 30f), quarter, new Vector3(2f, 3f, 4f));
        Vector3 moved = Vector3.Transform(Vector3.UnitX, pose.ToMatrix());
        Assert.True(Vector3.Distance(new Vector3(10f, 22f, 30f), moved) < 1e-5f, $"{moved}");

        NodePose3D read = Assert.NotNull(NodePose3D.FromMatrix(pose.ToMatrix()));
        Assert.True(Vector3.Distance(pose.Position, read.Position) < 1e-5f);
        Assert.True(Vector3.Distance(pose.Scale, read.Scale) < 1e-5f);
        Assert.True(MathF.Abs(Quaternion.Dot(pose.Rotation, read.Rotation)) > 0.9999f);
    }

    [Fact]
    public void Pose3D_HasNoPoseForAMatrixThatFlattensSpace()
    {
        Assert.Null(NodePose3D.FromMatrix(Matrix4x4.CreateScale(1f, 0f, 1f)));
    }
}
