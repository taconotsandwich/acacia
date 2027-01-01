using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tilemap3D;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The managed <see cref="CellOrientation"/> table against the fixture the
/// Rust table is pinned to, and the group operations over it.
/// </summary>
public class CellOrientationTests
{
    private static IEnumerable<CellOrientation> All() =>
        Enumerable.Range(0, CellOrientation.Count).Select(index => new CellOrientation(index));

    private static (int Index, int[] Rows)[] Fixture() =>
        File.ReadAllLines(Path.Combine(AppContext.BaseDirectory, "Fixtures/cell_orientations.txt"))
            .Where(line => line.Length > 0 && !line.StartsWith('#'))
            .Select(line => line.Split(' ', StringSplitOptions.RemoveEmptyEntries).Select(int.Parse).ToArray())
            .Select(values => (values[0], values[1..]))
            .ToArray();

    private static Vector3Int Column(int[] rows, int column) => new(rows[column], rows[3 + column], rows[6 + column]);

    [Fact]
    public void CellOrientationMatchesTheRustFixture()
    {
        var fixture = Fixture();
        Assert.Equal(CellOrientation.Count, fixture.Length);
        foreach (var (index, rows) in fixture)
        {
            var orientation = new CellOrientation(index);
            Assert.Equal(Column(rows, 0), orientation.Rotate(Vector3Int.Right));
            Assert.Equal(Column(rows, 1), orientation.Rotate(Vector3Int.Up));
            Assert.Equal(Column(rows, 2), orientation.Rotate(Vector3Int.Forward));
        }
    }

    [Fact]
    public void IndexSplitsIntoUpAndQuarterTurns()
    {
        Assert.Equal(default(CellOrientation), CellOrientation.Identity);
        Assert.Equal(0, CellOrientation.Identity.Index);
        foreach (CellOrientation orientation in All())
        {
            Assert.Equal(orientation, new CellOrientation(orientation.Up, orientation.QuarterTurns));
            Vector3Int up = orientation.Up switch
            {
                CellAxis.PositiveY => Vector3Int.Up,
                CellAxis.NegativeY => -Vector3Int.Up,
                CellAxis.PositiveX => Vector3Int.Right,
                CellAxis.NegativeX => -Vector3Int.Right,
                CellAxis.PositiveZ => Vector3Int.Forward,
                _ => -Vector3Int.Forward,
            };
            Assert.Equal(up, orientation.Rotate(Vector3Int.Up));
        }
        Assert.Throws<ArgumentOutOfRangeException>(() => new CellOrientation(24));
        Assert.Throws<ArgumentOutOfRangeException>(() => new CellOrientation(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() => new CellOrientation(CellAxis.PositiveY, 4));
        Assert.Throws<ArgumentOutOfRangeException>(() => new CellOrientation((CellAxis)6, 0));
    }

    [Fact]
    public void TheOrientationsAreClosedUnderProductAndInverse()
    {
        Assert.Equal(CellOrientation.Count, All().Distinct().Count());
        foreach (CellOrientation a in All())
        {
            Assert.Equal(CellOrientation.Identity, a * a.Inverse());
            Assert.Equal(CellOrientation.Identity, a.Inverse() * a);
            foreach (CellOrientation b in All())
            {
                var offset = new Vector3Int(1, 2, 3);
                Assert.Equal(a.Rotate(b.Rotate(offset)), (a * b).Rotate(offset));
            }
        }
    }

    [Fact]
    public void WorldAxisTurnsAreRightHanded()
    {
        CellOrientation identity = CellOrientation.Identity;
        Assert.Equal(Vector3Int.Forward, identity.RotateX().Rotate(Vector3Int.Up));
        Assert.Equal(-Vector3Int.Forward, identity.RotateY().Rotate(Vector3Int.Right));
        Assert.Equal(-Vector3Int.Right, identity.RotateZ().Rotate(Vector3Int.Up));
        foreach (CellOrientation orientation in All())
        {
            Assert.Equal(orientation, orientation.RotateY(4));
            Assert.Equal(orientation.RotateX(3), orientation.RotateX(-1));
            Assert.Equal(orientation, orientation.RotateZ(1).RotateZ(-1));
        }
    }

    [Fact]
    public void MatrixAndRotationAgreeWithRotate()
    {
        foreach (CellOrientation orientation in All())
        {
            foreach (Vector3Int axis in new[] { Vector3Int.Right, Vector3Int.Up, Vector3Int.Forward })
            {
                Vector3 expected = orientation.Rotate(axis).ToVector3();
                Assert.True(
                    Vector3.Distance(expected, Vector3.Transform(axis.ToVector3(), orientation.ToMatrix())) < 1e-6f
                );
                Assert.True(
                    Vector3.Distance(expected, Vector3.Transform(axis.ToVector3(), orientation.ToQuaternion())) < 1e-5f
                );
            }
            Assert.Equal(orientation, CellOrientation.FromRotation(orientation.ToQuaternion()));
        }
    }

    [Fact]
    public void FromRotationSnapsToTheNearestOrientation()
    {
        Quaternion nearlyAQuarterTurn = Quaternion.CreateFromAxisAngle(Vector3.UnitY, 80f * MathF.PI / 180f);
        Assert.Equal(CellOrientation.Identity.RotateY(), CellOrientation.FromRotation(nearlyAQuarterTurn));
        Quaternion tilted = Quaternion.CreateFromAxisAngle(Vector3.UnitX, 100f * MathF.PI / 180f);
        Assert.Equal(CellOrientation.Identity.RotateX(), CellOrientation.FromRotation(tilted));
        Assert.Equal(CellOrientation.Identity, CellOrientation.FromRotation(new Quaternion(float.NaN, 0f, 0f, 1f)));
    }
}
