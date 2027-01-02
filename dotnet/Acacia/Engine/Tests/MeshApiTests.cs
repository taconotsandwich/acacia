#nullable enable

using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Validation, <see cref="MeshRef"/> wire layout, and native round-trip tests
/// for <see cref="RuntimeMesh"/>, <see cref="MeshData"/>, and
/// <see cref="MeshFilter"/>.
/// </summary>
public class MeshApiTests
{
    private static readonly AssetId SomeId = AssetId.FromUuid(new Guid("0b6f1a52-3c1d-4f7e-9a40-6d2e8c5b7a11"));

    private static Vector3[] Triangle() => [new Vector3(0f, 0f, 0f), new Vector3(1f, 0f, 0f), new Vector3(0f, 2f, 0f)];

    // -- Managed validation before FFI crossing ----------------------------

    [Fact]
    public void RuntimeMesh_RejectsEmptyPositions()
    {
        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData { Positions = ReadOnlySpan<Vector3>.Empty, Indices = new uint[] { 0, 1, 2 } };
            _ = new RuntimeMesh(in data);
        });
    }

    [Fact]
    public void RuntimeMesh_RejectsNonFinitePositions()
    {
        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData
            {
                Positions = new[] { new Vector3(float.NaN, 0f, 0f), Vector3.UnitX, Vector3.UnitY },
                Indices = new uint[] { 0, 1, 2 },
            };
            _ = new RuntimeMesh(in data);
        });
    }

    [Fact]
    public void RuntimeMesh_RejectsEmptyIndices()
    {
        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData { Positions = Triangle(), Indices = ReadOnlySpan<uint>.Empty };
            _ = new RuntimeMesh(in data);
        });
    }

    [Fact]
    public void RuntimeMesh_RejectsNonTriangularIndices()
    {
        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData { Positions = Triangle(), Indices = new uint[] { 0, 1 } };
            _ = new RuntimeMesh(in data);
        });
    }

    [Fact]
    public void RuntimeMesh_RejectsOutOfRangeIndex()
    {
        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData { Positions = Triangle(), Indices = new uint[] { 0, 1, 9 } };
            _ = new RuntimeMesh(in data);
        });
    }

    [Fact]
    public void RuntimeMesh_RejectsMismatchedOptionalChannels()
    {
        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData
            {
                Positions = Triangle(),
                Indices = new uint[] { 0, 1, 2 },
                Normals = new[] { Vector3.UnitZ, Vector3.UnitZ },
            };
            _ = new RuntimeMesh(in data);
        });

        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData
            {
                Positions = Triangle(),
                Indices = new uint[] { 0, 1, 2 },
                UVs = new[] { Vector2.Zero },
            };
            _ = new RuntimeMesh(in data);
        });

        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData
            {
                Positions = Triangle(),
                Indices = new uint[] { 0, 1, 2 },
                Colors = new[] { Vector4.One, Vector4.One },
            };
            _ = new RuntimeMesh(in data);
        });

        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData
            {
                Positions = Triangle(),
                Indices = new uint[] { 0, 1, 2 },
                Tangents = new[] { Vector4.UnitX },
            };
            _ = new RuntimeMesh(in data);
        });
    }

    [Fact]
    public void RuntimeMesh_RejectsNonFiniteOptionalChannels()
    {
        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData
            {
                Positions = Triangle(),
                Indices = new uint[] { 0, 1, 2 },
                Normals = new[] { new Vector3(float.PositiveInfinity, 0f, 0f), Vector3.UnitZ, Vector3.UnitZ },
            };
            _ = new RuntimeMesh(in data);
        });

        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData
            {
                Positions = Triangle(),
                Indices = new uint[] { 0, 1, 2 },
                UVs = new[] { new Vector2(float.NaN, 0f), Vector2.UnitX, Vector2.UnitY },
            };
            _ = new RuntimeMesh(in data);
        });

        Assert.Throws<ArgumentException>(() =>
        {
            ReadOnlySpan<float> rawColors = [float.NaN, 0f, 0f, 1f, 1f, 1f, 1f, 1f, 1f, 1f, 1f, 1f];
            var data = new MeshData
            {
                Positions = Triangle(),
                Indices = new uint[] { 0, 1, 2 },
                Colors = MemoryMarshal.Cast<float, Vector4>(rawColors),
            };
            _ = new RuntimeMesh(in data);
        });

        Assert.Throws<ArgumentException>(() =>
        {
            var data = new MeshData
            {
                Positions = Triangle(),
                Indices = new uint[] { 0, 1, 2 },
                Tangents = new[] { new Vector4(0f, 0f, 0f, float.NegativeInfinity), Vector4.UnitX, Vector4.UnitX },
            };
            _ = new RuntimeMesh(in data);
        });
    }

    [Fact]
    public void GenerateNormals_ValidatesPositionsAndIndices()
    {
        Assert.Throws<ArgumentException>(() =>
            MeshData.GenerateNormals(ReadOnlySpan<Vector3>.Empty, new uint[] { 0, 1, 2 })
        );
        Assert.Throws<ArgumentException>(() =>
            MeshData.GenerateNormals(
                new[] { new Vector3(float.NaN, 0f, 0f), Vector3.UnitX, Vector3.UnitY },
                new uint[] { 0, 1, 2 }
            )
        );
        Assert.Throws<ArgumentException>(() => MeshData.GenerateNormals(Triangle(), ReadOnlySpan<uint>.Empty));
        Assert.Throws<ArgumentException>(() => MeshData.GenerateNormals(Triangle(), new uint[] { 0, 1 }));
        Assert.Throws<ArgumentException>(() => MeshData.GenerateNormals(Triangle(), new uint[] { 0, 1, 5 }));
    }

    // -- MeshRef semantics and FFI wire encoding ---------------------------

    [Fact]
    public void MeshRef_Empty_IsTheDefaultAndNamesNoKind()
    {
        Assert.Equal(default(MeshRef), MeshRef.Empty);
        Assert.True(MeshRef.Empty.IsEmpty);
        Assert.Null(MeshRef.Empty.Kind);
        Assert.Equal("MeshRef.Empty", MeshRef.Empty.ToString());
    }

    [Fact]
    public void MeshRef_AssetAndNullConversions()
    {
        MeshRef asset = AssetRef<MeshAsset>.From(SomeId);
        Assert.Equal(MeshKind.Asset, asset.Kind);
        Assert.False(asset.IsEmpty);
        Assert.Equal(asset, MeshRef.From(AssetRef<MeshAsset>.From(SomeId)));
        Assert.True(MeshRef.From(AssetRef<MeshAsset>.Empty).IsEmpty);

        Assert.Equal(MeshRef.Empty, MeshRef.From((RuntimeMesh?)null));
        MeshRef fromNull = (RuntimeMesh?)null;
        Assert.True(fromNull.IsEmpty);
    }

    [Fact]
    public void MeshRef_RuntimeOwnerKeepsHandleAfterDisposal()
    {
        var mesh = RuntimeMesh.WrapBorrowed(0x0000_0001_0000_0007);
        MeshRef reference = mesh;

        Assert.Equal(MeshKind.Runtime, reference.Kind);
        Assert.False(reference.IsEmpty);
        Assert.Equal("MeshRef(Runtime, 0x100000007)", reference.ToString());

        mesh.Dispose();
        Assert.Equal(reference, MeshRef.From(mesh));
    }

    [Fact]
    public unsafe void MeshRef_ToFfiAndFromFfi_RoundTrip()
    {
        FfiMeshRef empty = MeshRef.Empty.ToFfi();
        FfiMeshRef asset = MeshRef.From(AssetRef<MeshAsset>.From(SomeId)).ToFfi();
        FfiMeshRef runtime = MeshRef.From(RuntimeMesh.WrapBorrowed(0x0000_0003_0000_0001)).ToFfi();

        Assert.Equal(32, sizeof(FfiMeshRef));
        Assert.Equal(((byte)0, 0UL), (empty.Kind, empty.Handle));
        Assert.Equal(((byte)1, 0UL), (asset.Kind, asset.Handle));
        Assert.Equal(((byte)2, 0x0000_0003_0000_0001UL), (runtime.Kind, runtime.Handle));

        byte[] expected = new byte[16];
        UuidConvert.ToBigEndian(SomeId.Value, expected);
        Assert.Equal(expected, new ReadOnlySpan<byte>(asset.AssetId, 16).ToArray());
        Assert.Equal(new byte[16], new ReadOnlySpan<byte>(empty.AssetId, 16).ToArray());
        Assert.Equal(new byte[16], new ReadOnlySpan<byte>(runtime.AssetId, 16).ToArray());

        MeshRef[] references =
        [
            MeshRef.Empty,
            AssetRef<MeshAsset>.From(SomeId),
            RuntimeMesh.WrapBorrowed(0x0000_0003_0000_0001),
        ];
        foreach (MeshRef reference in references)
            Assert.Equal(reference, MeshRef.FromFfi(reference.ToFfi()));
    }

    [Fact]
    public void MeshRef_EqualityFollowsKindAndPayload()
    {
        MeshRef first = RuntimeMesh.WrapBorrowed(0x0000_0001_0000_0002);
        MeshRef same = RuntimeMesh.WrapBorrowed(0x0000_0001_0000_0002);
        MeshRef newer = RuntimeMesh.WrapBorrowed(0x0000_0002_0000_0002);

        Assert.True(first == same);
        Assert.False(first != same);
        Assert.Equal(first.GetHashCode(), same.GetHashCode());
        Assert.True(first != newer);
        Assert.False(first.Equals((object)newer));
        Assert.True(first.Equals((object)same));
    }

    // -- Native FFI round-trips --------------------------------------------

    [Fact]
    public void GenerateNormals_ComputesSmoothAreaWeightedNormalsNatively()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "rendering3d.runtime-mesh-normals",
                "acacia_runtime_mesh_generate_normals",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        Vector3[] positions =
        [
            new Vector3(0f, 0f, 0f),
            new Vector3(1f, 0f, 0f),
            new Vector3(0f, 1f, 0f),
            new Vector3(0f, 0f, 1f),
        ];
        uint[] indices = [0, 1, 2, 0, 2, 3];

        Vector3[] normals = MeshData.GenerateNormals(positions, indices);
        Assert.Equal(4, normals.Length);

        Vector3 expectedShared = Vector3.Normalize(new Vector3(1f, 0f, 1f));
        Assert.True(Vector3.Distance(normals[0], expectedShared) < 1e-5f);
        Assert.True(Vector3.Distance(normals[1], Vector3.UnitZ) < 1e-5f);
        Assert.True(Vector3.Distance(normals[2], expectedShared) < 1e-5f);
        Assert.True(Vector3.Distance(normals[3], Vector3.UnitX) < 1e-5f);
    }

    [Fact]
    public void RuntimeMesh_CreateUpdateDisposeAndMeshFilterRoundTrip()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "rendering3d.runtime-mesh",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_entity_create",
                "acacia_runtime_mesh_create",
                "acacia_runtime_mesh_update",
                "acacia_runtime_mesh_get_info",
                "acacia_runtime_mesh_destroy",
                "acacia_mesh_filter_get",
                "acacia_mesh_filter_set",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        ulong worldHandle = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, worldHandle);
        try
        {
            Vector3[] positions = Triangle();
            uint[] indices = [0, 1, 2];
            Vector3[] normals = MeshData.GenerateNormals(positions, indices);
            Vector2[] uvs = [Vector2.Zero, Vector2.UnitX, Vector2.UnitY];

            var initial = new MeshData
            {
                Positions = positions,
                Indices = indices,
                Normals = normals,
                UVs = uvs,
            };

            RuntimeMesh mesh = new(in initial);
            try
            {
                Assert.Equal(3, mesh.VertexCount);
                Assert.Equal(3, mesh.IndexCount);
                Assert.Equal(new Vector3(0f, 0f, 0f), mesh.Bounds.Min);
                Assert.Equal(new Vector3(1f, 2f, 0f), mesh.Bounds.Max);

                Entity entity = NativeMethods.acacia_entity_create();
                MeshFilter filter = MeshFilter.Add(entity, mesh);
                Assert.Equal(MeshRef.From(mesh), filter.Mesh);
                Assert.Equal(MeshKind.Runtime, filter.Mesh.Kind);

                // Assigning an AssetRef<MeshAsset> implicitly replaces the runtime mesh.
                AssetRef<MeshAsset> asset = AssetRef<MeshAsset>.From(SomeId);
                filter.Mesh = asset;
                Assert.Equal(MeshRef.From(asset), filter.Mesh);
                Assert.Equal(MeshKind.Asset, filter.Mesh.Kind);

                // Assigning RuntimeMesh implicitly switches back.
                filter.Mesh = mesh;
                Assert.Equal(MeshRef.From(mesh), filter.Mesh);

                // Update in place with a larger quad, colors, and explicit tangents.
                Vector3[] quadPositions =
                [
                    new Vector3(-1f, -1f, 0f),
                    new Vector3(3f, -1f, 0f),
                    new Vector3(3f, 5f, 0f),
                    new Vector3(-1f, 5f, 0f),
                ];
                uint[] quadIndices = [0, 1, 2, 0, 2, 3];
                Vector4[] quadColors = [Vector4.UnitX, Vector4.UnitY, new(0f, 0f, 4f, 1f), Vector4.One];
                Vector4[] quadTangents = [Vector4.UnitX, Vector4.UnitX, Vector4.UnitX, Vector4.UnitX];
                var updated = new MeshData
                {
                    Positions = quadPositions,
                    Indices = quadIndices,
                    Normals = MeshData.GenerateNormals(quadPositions, quadIndices),
                    UVs = [Vector2.Zero, Vector2.UnitX, Vector2.One, Vector2.UnitY],
                    Colors = quadColors,
                    Tangents = quadTangents,
                };
                mesh.Update(in updated);

                Assert.Equal(4, mesh.VertexCount);
                Assert.Equal(6, mesh.IndexCount);
                Assert.Equal(new Vector3(-1f, -1f, 0f), mesh.Bounds.Min);
                Assert.Equal(new Vector3(3f, 5f, 0f), mesh.Bounds.Max);

                // Clearing filter to Empty round-trips cleanly.
                filter.Mesh = MeshRef.Empty;
                Assert.True(filter.Mesh.IsEmpty);
            }
            finally
            {
                MeshRef staleRef = mesh;
                mesh.Dispose();
                Assert.Equal(staleRef, MeshRef.From(mesh));
            }

            Assert.Throws<ObjectDisposedException>(() => _ = mesh.VertexCount);
            Assert.Throws<ObjectDisposedException>(() => _ = mesh.IndexCount);
            Assert.Throws<ObjectDisposedException>(() => _ = mesh.Bounds);
            Assert.Throws<ObjectDisposedException>(() =>
            {
                var data = new MeshData { Positions = Triangle(), Indices = new uint[] { 0, 1, 2 } };
                mesh.Update(in data);
            });
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(worldHandle));
        }
    }
}
