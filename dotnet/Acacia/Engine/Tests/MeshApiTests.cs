using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Validation and wiring coverage for the script-facing <see cref="Mesh"/> API
/// (<see cref="Mesh.Create"/> / <see cref="Mesh.Update"/> / <see cref="Mesh.Release"/>).
///
/// The <see cref="MeshData"/> contract is validated in managed code before any
/// FFI crossing, so the validation cases here run without a native world. The
/// full create/update/release round-trip through the asset server (bounds,
/// reload eviction, use-after-release) is covered by the Rust FFI tests in
/// <c>crates/acacia-scripting-ffi/src/ffi/mesh.rs</c>, which set up a real
/// <c>World</c> + <c>AssetServer</c>; the unit-test host has no way to install a
/// global world pointer.
/// </summary>
public class MeshApiTests
{
    private static Vector3[] Triangle() => new[]
    {
        new Vector3(0f, 0f, 0f),
        new Vector3(1f, 0f, 0f),
        new Vector3(0f, 1f, 0f),
    };

    [Fact]
    public void Create_RejectsEmptyPositions()
    {
        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData
            {
                Positions = ReadOnlySpan<Vector3>.Empty,
                Indices = new uint[] { 0, 1, 2 },
            };
            Mesh.Create(in data);
        });
    }

    [Fact]
    public void Create_RejectsEmptyIndices()
    {
        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData
            {
                Positions = Triangle(),
                Indices = ReadOnlySpan<uint>.Empty,
            };
            Mesh.Create(in data);
        });
    }

    [Fact]
    public void Create_RejectsNonTriangularIndices()
    {
        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData
            {
                Positions = Triangle(),
                Indices = new uint[] { 0, 1 },
            };
            Mesh.Create(in data);
        });
    }

    [Fact]
    public void Create_RejectsOutOfRangeIndex()
    {
        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData
            {
                Positions = Triangle(),
                Indices = new uint[] { 0, 1, 9 },
            };
            Mesh.Create(in data);
        });
    }

    [Fact]
    public void Create_RejectsMismatchedNormals()
    {
        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData
            {
                Positions = Triangle(),
                Indices = new uint[] { 0, 1, 2 },
                Normals = new[] { Vector3.UnitZ, Vector3.UnitZ },
            };
            Mesh.Create(in data);
        });
    }

    [Fact]
    public void Create_RejectsMismatchedUvs()
    {
        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData
            {
                Positions = Triangle(),
                Indices = new uint[] { 0, 1, 2 },
                Uvs = new[] { Vector2.Zero },
            };
            Mesh.Create(in data);
        });
    }

    [Fact]
    public void Create_RejectsMismatchedColors()
    {
        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData
            {
                Positions = Triangle(),
                Indices = new uint[] { 0, 1, 2 },
                Colors = new[] { Color.Red, Color.Green },
            };
            Mesh.Create(in data);
        });
    }

    [Fact]
    public void Update_RejectsEmptyReference()
    {
        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData
            {
                Positions = Triangle(),
                Indices = new uint[] { 0, 1, 2 },
            };
            Mesh.Update(AssetRef<MeshAsset>.Empty, in data);
        });
    }

    [Fact]
    public void Update_ValidatesDataBeforeNativeCall()
    {
        // A non-empty reference but malformed data must throw ArgumentException
        // before any FFI crossing.
        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData
            {
                Positions = Triangle(),
                Indices = new uint[] { 0, 1 },
            };
            Mesh.Update(AssetRef<MeshAsset>.From(Guid.NewGuid()), in data);
        });
    }

    [Fact]
    public void Release_RejectsEmptyReference()
    {
        Assert.Throws<ArgumentException>(() => Mesh.Release(AssetRef<MeshAsset>.Empty));
    }

    [Fact]
    public void Create_WithValidData_ReachesNativeLayer()
    {
        // The FFI symbol must resolve (no EntryPointNotFoundException, proving
        // retention) and the validated data must marshal across the boundary.
        // With no global world installed in the test host, the native side
        // reports an error which surfaces as InvalidOperationException -- the
        // realistic boundary other engine APIs hit in unit tests. If the runtime
        // dylib was not built, the FFI resolver throws too; either way the call
        // is wired, never a silent success on bad state.
        if (!NativeFfiFixture.IsAvailable(
                "rendering.mesh-create",
                "acacia_mesh_create_from_data",
                "acacia_get_last_error",
                "acacia_clear_error"))
            return; // Fresh checkout without a built runtime: nothing to probe.

        // MeshData is a ref struct, so it cannot be captured by an Assert.Throws
        // lambda; assert the thrown type via a local try/catch instead.
        Exception? caught = null;
        try
        {
            var data = new MeshData
            {
                Positions = Triangle(),
                Indices = new uint[] { 0, 1, 2 },
                Normals = new[] { Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ },
                Uvs = new[] { Vector2.Zero, Vector2.UnitX, Vector2.UnitY },
            };
            Mesh.Create(in data);
        }
        catch (Exception ex)
        {
            caught = ex;
        }

        Assert.IsType<InvalidOperationException>(caught);
    }
}
