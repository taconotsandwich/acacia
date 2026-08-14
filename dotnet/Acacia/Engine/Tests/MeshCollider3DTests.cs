using System.Numerics;
using Acacia.Engine.Rendering;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Validation and wiring coverage for <see cref="MeshCollider3D.SetMesh"/>, which takes
/// <see cref="ReadOnlySpan{Vector3}"/> vertices and <see cref="ReadOnlySpan{UInt32}"/>
/// indices (aligned with the <see cref="Mesh"/>/<see cref="MeshData"/> API).
///
/// The geometry contract is validated in managed code before any FFI crossing, so the
/// validation cases run without a native world. Because <c>SetMesh</c> takes spans, the
/// cases cannot use an <see cref="Assert.Throws"/> lambda (a span cannot be captured); they
/// assert the thrown type via a local try/catch instead.
/// </summary>
public class MeshCollider3DTests
{
    private static EntityRef TestEntity(ulong bits) => new(new Entity { Bits = bits });

    private static Vector3[] Triangle() => new[]
    {
        new Vector3(0f, 0f, 0f),
        new Vector3(1f, 0f, 0f),
        new Vector3(0f, 1f, 0f),
    };

    private static Exception? Capture(Action action)
    {
        try
        {
            action();
            return null;
        }
        catch (Exception ex)
        {
            return ex;
        }
    }

    [Fact]
    public void SetMesh_RejectsEmptyVertices()
    {
        var collider = new MeshCollider3D(TestEntity(201));
        Exception? caught = Capture(() =>
            collider.SetMesh(ReadOnlySpan<Vector3>.Empty, new uint[] { 0, 1, 2 }));
        Assert.IsAssignableFrom<ArgumentException>(caught);
    }

    [Fact]
    public void SetMesh_RejectsEmptyIndices()
    {
        var collider = new MeshCollider3D(TestEntity(202));
        Exception? caught = Capture(() =>
            collider.SetMesh(Triangle(), ReadOnlySpan<uint>.Empty));
        Assert.IsAssignableFrom<ArgumentException>(caught);
    }

    [Fact]
    public void SetMesh_RejectsNonTriangularIndices()
    {
        var collider = new MeshCollider3D(TestEntity(203));
        Exception? caught = Capture(() =>
            collider.SetMesh(Triangle(), new uint[] { 0, 1 }));
        Assert.IsAssignableFrom<ArgumentException>(caught);
    }

    [Fact]
    public void SetMesh_RejectsOutOfRangeIndex()
    {
        var collider = new MeshCollider3D(TestEntity(204));
        Exception? caught = Capture(() =>
            collider.SetMesh(Triangle(), new uint[] { 0, 1, 9 }));
        Assert.IsAssignableFrom<ArgumentException>(caught);
    }

    [Fact]
    public void SetMesh_RejectsNonFiniteVertex()
    {
        var collider = new MeshCollider3D(TestEntity(205));
        Vector3[] verts =
        {
            new Vector3(float.NaN, 0f, 0f),
            new Vector3(1f, 0f, 0f),
            new Vector3(0f, 1f, 0f),
        };
        Exception? caught = Capture(() => collider.SetMesh(verts, new uint[] { 0, 1, 2 }));
        Assert.IsAssignableFrom<ArgumentException>(caught);
    }

    [Fact]
    public void SetMesh_WithValidData_ReachesNativeLayer()
    {
        // The FFI symbol must resolve (no EntryPointNotFoundException, proving retention) and
        // the validated span data must marshal across the uint-index boundary. With no global
        // world installed in the test host, the native side reports an error which surfaces as
        // the physics-failure InvalidOperationException -- the realistic boundary other engine
        // APIs hit in unit tests. Either way the call is wired, never a silent success.
        if (!NativeFfiFixture.IsAvailable(
                "physics.trimesh-collider",
                "acacia_trimesh_collider_set",
                "acacia_get_last_error",
                "acacia_clear_error"))
            return; // Fresh checkout without a built runtime: nothing to probe.

        var collider = new MeshCollider3D(TestEntity(206));
        Exception? caught = Capture(() =>
            collider.SetMesh(Triangle(), new uint[] { 0, 1, 2 }));

        Assert.IsType<InvalidOperationException>(caught);
    }
}
