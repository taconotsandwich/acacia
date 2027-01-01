#nullable enable

using System.Buffers.Binary;
using System.Numerics;
using System.Text;
using Acacia.Engine.Gizmos;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public class GizmosApiTests
{
    [Fact]
    public void Gizmos2D_EncodesHeaderPolygonIconAndLabelWithExpectedWireLayout()
    {
        Gizmos2D.ResetForTests();
        try
        {
            var iconGuid = new Guid("12345678-9abc-def0-1234-56789abcdef0");
            Span<Vector2> tri = stackalloc Vector2[] { new(0f, 0f), new(2f, 0f), new(1f, 3f) };

            Gizmos2D.Line(new Vector2(1f, 2f), new Vector2(3f, 4f), Color.Red);
            Gizmos2D.PolygonFilled(tri, Color.Green);
            Gizmos2D.Icon(new Vector2(5f, 6f), AssetRef<TextureAsset>.From(new AssetId(iconGuid)), 24f, Color.White);
            Gizmos2D.Label(new Vector2(7f, 8f), "hello", Color.Blue, 18f);

            byte[] bytes = Gizmos2D.CaptureAndResetForTests();
            AssertHeader(bytes, expectedIs2D: true);

            int offset = 8;
            // 0x10 Line2D: a(8) + b(8) + color(16)
            Assert.Equal(0x10, bytes[offset++]);
            Assert.Equal(1f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset, 4)));
            Assert.Equal(2f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset + 4, 4)));
            offset += 8 + 8 + 16;

            // 0x1B Polygon2D: count(4) + pts(count * 8) + filled(1) + color(16)
            Assert.Equal(0x1B, bytes[offset++]);
            Assert.Equal(3u, BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(offset, 4)));
            offset += 4;
            Assert.Equal(1f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset + 16, 4)));
            Assert.Equal(3f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset + 20, 4)));
            offset += 3 * 8;
            Assert.Equal(1, bytes[offset++]);
            offset += 16;

            // 0x50 Icon: pos(12) + kind(1) + handle(8) + uuidBigEndian(16) + sizePx(4) + color(16)
            Assert.Equal(0x50, bytes[offset++]);
            offset += 12;
            Assert.Equal((byte)TextureKind.Texture, bytes[offset++]);
            Assert.Equal(0ul, BinaryPrimitives.ReadUInt64LittleEndian(bytes.AsSpan(offset, 8)));
            offset += 8;
            Span<byte> expectedUuid = stackalloc byte[16];
            UuidConvert.ToBigEndian(iconGuid, expectedUuid);
            Assert.True(expectedUuid.SequenceEqual(bytes.AsSpan(offset, 16)));
            offset += 16;
            Assert.Equal(24f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset, 4)));
            offset += 4 + 16;

            // 0x51 Label: pos(12) + fontSizePx(4) + color(16) + len(4) + utf8
            Assert.Equal(0x51, bytes[offset++]);
            offset += 12;
            Assert.Equal(18f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset, 4)));
            offset += 4 + 16;
            Assert.Equal(5u, BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(offset, 4)));
            offset += 4;
            Assert.Equal("hello", Encoding.UTF8.GetString(bytes, offset, 5));
            offset += 5;

            Assert.Equal(bytes.Length, offset);
        }
        finally
        {
            Gizmos2D.ResetForTests();
        }
    }

    [Fact]
    public void Icon_WritesEveryTextureKindAndRecordsNothingForAnEmptyTexture()
    {
        Gizmos3D.ResetForTests();
        try
        {
            var targetGuid = new Guid("0b6f1a52-3c1d-4f7e-9a40-6d2e8c5b7a11");
            Gizmos3D.Icon(Vector3.Zero, TextureRef.Empty, 16f, Color.White);
            Assert.Equal(8, Gizmos3D.CaptureAndResetForTests().Length);

            Gizmos3D.Icon(Vector3.One, RuntimeTexture.WrapBorrowed(0x0000_0003_0000_0001), 16f, Color.White);
            Gizmos3D.Icon(Vector3.One, RuntimeRenderTexture.WrapBorrowed(0x0000_0004_0000_0002), 16f, Color.White);
            Gizmos3D.Icon(Vector3.One, AssetRef<RenderTextureAsset>.From(new AssetId(targetGuid)), 16f, Color.White);
            byte[] bytes = Gizmos3D.CaptureAndResetForTests();
            AssertHeader(bytes, expectedIs2D: false);

            byte[] targetUuid = new byte[16];
            UuidConvert.ToBigEndian(targetGuid, targetUuid);
            byte[] noUuid = new byte[16];
            int offset = 8;
            foreach (
                (TextureKind kind, ulong handle) in new[]
                {
                    (TextureKind.RuntimeTexture, 0x0000_0003_0000_0001ul),
                    (TextureKind.RuntimeRenderTexture, 0x0000_0004_0000_0002ul),
                    (TextureKind.RenderTexture, 0ul),
                }
            )
            {
                Assert.Equal(0x50, bytes[offset++]);
                offset += 12;
                Assert.Equal((byte)kind, bytes[offset++]);
                Assert.Equal(handle, BinaryPrimitives.ReadUInt64LittleEndian(bytes.AsSpan(offset, 8)));
                offset += 8;
                byte[] expectedUuid = kind == TextureKind.RenderTexture ? targetUuid : noUuid;
                Assert.True(expectedUuid.AsSpan().SequenceEqual(bytes.AsSpan(offset, 16)));
                offset += 16;
                Assert.Equal(16f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset, 4)));
                offset += 4 + 16;
            }
            Assert.Equal(bytes.Length, offset);

            var retained = new RetainedGizmo2D();
            retained.Icon(Vector2.Zero, TextureRef.Empty, 16f, Color.White);
            Assert.True(retained.IsEmpty);
            Assert.Throws<ArgumentOutOfRangeException>(() =>
                Gizmos3D.Icon(Vector3.Zero, TextureRef.Empty, 0f, Color.White)
            );
        }
        finally
        {
            Gizmos3D.ResetForTests();
        }
    }

    [Fact]
    public void Gizmos3D_EncodesWireBoxFrustumAndPlaneCorrectly()
    {
        Gizmos3D.ResetForTests();
        try
        {
            var pose = new NodePose3D(new Vector3(1f, 2f, 3f), Quaternion.Identity, new Vector3(2f, 3f, 4f));
            var frustum = new Frustum(
                new Plane(Vector3.UnitX, 1f),
                new Plane(-Vector3.UnitX, 2f),
                new Plane(Vector3.UnitY, 3f),
                new Plane(-Vector3.UnitY, 4f),
                new Plane(Vector3.UnitZ, 5f),
                new Plane(-Vector3.UnitZ, 6f)
            );

            Gizmos3D.WireBox(pose, new Vector3(1f, 2f, 3f), Color.Red);
            Gizmos3D.Frustum(frustum, Color.Blue);
            Gizmos3D.Plane(new Plane(Vector3.UnitY, -3f), 4f, Color.Green);
            ReadOnlySpan<Vector3> meshVertices = stackalloc Vector3[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitY };
            ReadOnlySpan<uint> meshIndices = stackalloc uint[] { 0u, 1u, 2u };
            Gizmos3D.MeshFilled(meshVertices, meshIndices, Color.White);

            byte[] bytes = Gizmos3D.CaptureAndResetForTests();
            AssertHeader(bytes, expectedIs2D: false);

            int offset = 8;
            // 0x37 WireBox3D: pos(12) + rot(16) + scaledSize(12) + color(16)
            Assert.Equal(0x37, bytes[offset++]);
            offset += 12 + 16;
            Assert.Equal(2f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset, 4)));
            Assert.Equal(6f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset + 4, 4)));
            Assert.Equal(12f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset + 8, 4)));
            offset += 12 + 16;

            // 0x3E Frustum3D: 6 * (normal(12) + d(4)) + color(16)
            Assert.Equal(0x3E, bytes[offset++]);
            Assert.Equal(1f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset + 12, 4)));
            Assert.Equal(6f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset + 5 * 16 + 12, 4)));
            offset += 6 * 16 + 16;

            // 0x3F Plane3D: point(12) + normal(12) + size(4) + color(16)
            Assert.Equal(0x3F, bytes[offset++]);
            Assert.Equal(3f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset + 4, 4)));
            Assert.Equal(1f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset + 16, 4)));
            Assert.Equal(4f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset + 24, 4)));
            offset += 12 + 12 + 4 + 16;

            // 0x47 Mesh3D: vertCount(4) + verts(3 * 12) + idxCount(4) + indices(3 * 4) + color(16)
            Assert.Equal(0x47, bytes[offset++]);
            Assert.Equal(3u, BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(offset, 4)));
            offset += 4 + 3 * 12;
            Assert.Equal(3u, BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(offset, 4)));
            offset += 4 + 3 * 4 + 16;

            Assert.Equal(bytes.Length, offset);
        }
        finally
        {
            Gizmos3D.ResetForTests();
        }
    }

    [Fact]
    public void Gizmos2D_PushMatrixWritesTheFlatTransformAsARowMajorMatrix()
    {
        Gizmos2D.ResetForTests();
        try
        {
            Gizmos2D.PushMatrix(new Matrix3x2(1f, 2f, 3f, 4f, 5f, 6f));
            Assert.True(Gizmos2D.PopMatrix());

            byte[] bytes = Gizmos2D.CaptureAndResetForTests();
            AssertHeader(bytes, expectedIs2D: true);
            Assert.Equal(0x03, bytes[8]);
            float[] expected = [1f, 2f, 0f, 0f, 3f, 4f, 0f, 0f, 0f, 0f, 1f, 0f, 5f, 6f, 0f, 1f];
            for (int i = 0; i < expected.Length; i++)
                Assert.Equal(expected[i], BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(9 + i * 4, 4)));
        }
        finally
        {
            Gizmos2D.ResetForTests();
        }
    }

    [Fact]
    public void Scopes_AreBalancedAndDisposeIsIdempotent()
    {
        Gizmos2D.ResetForTests();
        Gizmos3D.ResetForTests();
        try
        {
            GizmoScope2D empty2 = default;
            GizmoScope3D empty3 = default;
            empty2.Dispose();
            empty3.Dispose();

            Assert.False(Gizmos2D.PopStyle());
            Assert.False(Gizmos2D.PopMatrix());

            using (GizmoScope3D s1 = Gizmos3D.WithColor(Color.Red))
            using (
                GizmoScope3D s2 = Gizmos3D.WithPose(
                    new NodePose3D(new Vector3(4f, 0f, 0f), Quaternion.Identity, Vector3.One)
                )
            )
            {
                Gizmos3D.Line(Vector3.Zero, Vector3.UnitZ, Color.White);
                s2.Dispose();
                s2.Dispose();
            }

            byte[] bytes = Gizmos3D.CaptureAndResetForTests();
            AssertHeader(bytes, expectedIs2D: false);
            int offset = 8;
            Assert.Equal(0x01, bytes[offset]);
            offset += 1 + 42;
            Assert.Equal(0x03, bytes[offset]);
            offset += 1 + 64;
            Assert.Equal(0x30, bytes[offset]);
            offset += 1 + 12 + 12 + 16;
            Assert.Equal(0x04, bytes[offset++]);
            Assert.Equal(0x02, bytes[offset++]);
            Assert.Equal(bytes.Length, offset);
        }
        finally
        {
            Gizmos2D.ResetForTests();
            Gizmos3D.ResetForTests();
        }
    }

    [Fact]
    public void Stamp_WritesThePoseAndTheRecordedCommandsWithoutTheirHeader()
    {
        Gizmos2D.ResetForTests();
        try
        {
            var gizmo = new RetainedGizmo2D();
            Gizmos2D.Stamp(NodePose2D.Identity, gizmo);
            Assert.Equal(8, Gizmos2D.CaptureAndResetForTests().Length);

            gizmo.Circle(Vector2.Zero, 2f, Color.White);
            Gizmos2D.Stamp(new NodePose2D(new Vector2(5f, 1f), 0f, Vector2.One), gizmo);
            byte[] bytes = Gizmos2D.CaptureAndResetForTests();
            AssertHeader(bytes, expectedIs2D: true);
            // 0x05 Stamp: matrix(64) + length(4) + commands
            int offset = 8;
            Assert.Equal(0x05, bytes[offset++]);
            Assert.Equal(5f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset + 48, 4)));
            Assert.Equal(1f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(offset + 52, 4)));
            offset += 64;
            uint length = BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(offset, 4));
            offset += 4;
            Assert.Equal(1u + 8 + 4 + 16, length);
            Assert.True(gizmo.GetBodySpan().SequenceEqual(bytes.AsSpan(offset)));
            Assert.Equal(bytes.Length, offset + (int)length);
        }
        finally
        {
            Gizmos2D.ResetForTests();
        }
    }

    [Fact]
    public void Recording_CarriesItsHeaderAndIsEmptyWhenNothingIsDrawn()
    {
        var gizmo = new RetainedGizmo3D();
        using (gizmo.WithColor(Color.Green))
            Assert.Throws<InvalidOperationException>(() => gizmo.GetRecording().Length);
        Assert.Equal(0, gizmo.GetRecording().Length);

        gizmo.WireSphere(Vector3.Zero, 1.5f, Color.White);
        byte[] recording = gizmo.GetRecording().ToArray();
        AssertHeader(recording, expectedIs2D: false);
        Assert.True(gizmo.GetBodySpan().SequenceEqual(recording.AsSpan(8)));
    }

    [Fact]
    public void Style_UnsetReadsAsTheDefaultsAndDepthModeCarriesTheOccludedAlpha()
    {
        GizmoStyle unset = default;
        Assert.Equal(GizmoStyle.Default, unset);
        Assert.Equal(Color.White, unset.Color);
        Assert.Equal(1.5f, unset.LineWidthPx);
        Assert.Equal(12f, unset.DashPeriodPx);
        Assert.Equal(RenderLayerMask.All, unset.LayerMask);
        Assert.Equal(GizmoDepthMode.DepthTested, unset.DepthMode);
        GizmoStyle spelled = new() { Color = Color.White, LineWidthPx = 1.5f };
        Assert.Equal(unset, spelled);
        Assert.Equal(unset.GetHashCode(), spelled.GetHashCode());
        Assert.NotEqual(unset, unset.WithLayerMask(RenderLayerMask.None));

        GizmoDepthMode occluded = GizmoDepthMode.Occluded(0.4f);
        Assert.Equal(0.4f, occluded.OccludedAlpha);
        Assert.NotEqual(occluded, GizmoDepthMode.Occluded(0.5f));
        Assert.Null(GizmoDepthMode.Overlay.OccludedAlpha);
        Assert.Equal(default, GizmoDepthMode.DepthTested);
        Assert.Throws<ArgumentOutOfRangeException>(() => GizmoDepthMode.Occluded(1.1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => GizmoDepthMode.Occluded(float.NaN));
        Assert.Equal(GizmoGroup.User(0), GizmoGroup.UserStart);

        Gizmos3D.ResetForTests();
        try
        {
            using (Gizmos3D.WithDepthMode(occluded)) { }
            byte[] bytes = Gizmos3D.CaptureAndResetForTests();
            // 0x01 PushStyle: color(16) + width(4) + depth(1) + line(1) + join(1) + cap(1) + dash(4) + seconds(4)
            Assert.Equal(1, bytes[8 + 1 + 20]);
            Assert.Equal(0.4f, BinaryPrimitives.ReadSingleLittleEndian(bytes.AsSpan(8 + 1 + 32, 4)));
        }
        finally
        {
            Gizmos3D.ResetForTests();
        }
    }

    [Fact]
    public void RetainedGizmo3D_BoxFilledCenterOverload_MatchesIdentityPoseOverload()
    {
        var center = new Vector3(1f, 2f, 3f);
        var size = new Vector3(4f, 5f, 6f);
        Color color = Color.Green;

        var byCenter = new RetainedGizmo3D();
        byCenter.BoxFilled(center, size, color);
        Assert.False(byCenter.IsEmpty);

        var byPose = new RetainedGizmo3D();
        byPose.BoxFilled(new NodePose3D(center, Quaternion.Identity, Vector3.One), size, color);

        ReadOnlySpan<byte> body = byCenter.GetBodySpan();
        Assert.True(body.SequenceEqual(byPose.GetBodySpan()));
        // 0x38 Box3D: pos(12) + rot(16) + size(12) + color(16)
        Assert.Equal(1 + 12 + 16 + 12 + 16, body.Length);
        Assert.Equal(0x38, body[0]);
        Assert.Equal(1f, BinaryPrimitives.ReadSingleLittleEndian(body.Slice(1, 4)));
        Assert.Equal(2f, BinaryPrimitives.ReadSingleLittleEndian(body.Slice(5, 4)));
        Assert.Equal(3f, BinaryPrimitives.ReadSingleLittleEndian(body.Slice(9, 4)));
        Assert.Equal(1f, BinaryPrimitives.ReadSingleLittleEndian(body.Slice(25, 4)));
        Assert.Equal(4f, BinaryPrimitives.ReadSingleLittleEndian(body.Slice(29, 4)));
        Assert.Equal(5f, BinaryPrimitives.ReadSingleLittleEndian(body.Slice(33, 4)));
        Assert.Equal(6f, BinaryPrimitives.ReadSingleLittleEndian(body.Slice(37, 4)));
    }

    [Fact]
    public void ValidationGuards_RejectInvalidInputsBeforeBufferMutation()
    {
        Gizmos2D.ResetForTests();
        Gizmos3D.ResetForTests();
        try
        {
            Assert.Throws<ArgumentOutOfRangeException>(() => Gizmos2D.Circle(Vector2.Zero, -1f, Color.White));
            Assert.Throws<ArgumentOutOfRangeException>(() =>
                Gizmos2D.Line(new Vector2(float.NaN, 0f), Vector2.One, Color.White)
            );
            Assert.Throws<ArgumentOutOfRangeException>(() => Gizmos3D.WithDuration(-0.5f));
            Assert.Throws<ArgumentOutOfRangeException>(() =>
                Gizmos2D.Grid(Vector2.Zero, Vector2.One, -1, 1, Color.White)
            );
            Assert.Throws<ArgumentOutOfRangeException>(() =>
                Gizmos3D.Bezier(Vector3.Zero, Vector3.UnitX, Vector3.UnitY, Vector3.UnitZ, -1, Color.White)
            );
            Assert.Throws<ArgumentNullException>(() => Gizmos3D.Label(Vector3.Zero, null!, Color.White));
            Assert.Throws<ArgumentOutOfRangeException>(() => Gizmos3D.Label(Vector3.Zero, "x", Color.White, 0f));
            Assert.Throws<EncoderFallbackException>(() => Gizmos3D.Label(Vector3.Zero, "\uD800", Color.White));
            Assert.Throws<ArgumentNullException>(() => Gizmos2D.Stamp(NodePose2D.Identity, null!));
            Assert.Throws<ArgumentOutOfRangeException>(() => GizmoStyle.Default.WithLineWidth(0f));
            Assert.Throws<ArgumentOutOfRangeException>(() => GizmoConfig.SetGroupStyle(GizmoGroup.General, 0f, 1f));
            Assert.Throws<ArgumentOutOfRangeException>(() => GizmoConfig.SetGroupStyle(GizmoGroup.General, 1f, 1.5f));

            Gizmos2D.Line(Vector2.Zero, Vector2.One, Color.White);
            byte[] bytes = Gizmos2D.CaptureAndResetForTests();
            Assert.Equal(8 + 1 + 8 + 8 + 16, bytes.Length);
        }
        finally
        {
            Gizmos2D.ResetForTests();
            Gizmos3D.ResetForTests();
        }
    }

    [Fact]
    public void Triangles2DAnd3D_EncodeExpectedOpcodesAndVertices()
    {
        Gizmos2D.ResetForTests();
        Gizmos3D.ResetForTests();
        try
        {
            Gizmos2D.Triangle(new Vector2(1f, 2f), new Vector2(3f, 4f), new Vector2(5f, 6f), Color.Red);
            byte[] bytes2 = Gizmos2D.CaptureAndResetForTests();
            AssertHeader(bytes2, expectedIs2D: true);
            Assert.Equal(0x22, bytes2[8]);
            Assert.Equal(1f, BinaryPrimitives.ReadSingleLittleEndian(bytes2.AsSpan(9, 4)));
            Assert.Equal(6f, BinaryPrimitives.ReadSingleLittleEndian(bytes2.AsSpan(29, 4)));
            Assert.Equal(8 + 1 + 24 + 16, bytes2.Length);

            Gizmos3D.Triangle(new Vector3(1f, 2f, 3f), new Vector3(4f, 5f, 6f), new Vector3(7f, 8f, 9f), Color.Green);
            byte[] bytes3 = Gizmos3D.CaptureAndResetForTests();
            AssertHeader(bytes3, expectedIs2D: false);
            Assert.Equal(0x48, bytes3[8]);
            Assert.Equal(1f, BinaryPrimitives.ReadSingleLittleEndian(bytes3.AsSpan(9, 4)));
            Assert.Equal(9f, BinaryPrimitives.ReadSingleLittleEndian(bytes3.AsSpan(41, 4)));
            Assert.Equal(8 + 1 + 36 + 16, bytes3.Length);
        }
        finally
        {
            Gizmos2D.ResetForTests();
            Gizmos3D.ResetForTests();
        }
    }

    private static void AssertHeader(byte[] bytes, bool expectedIs2D)
    {
        Assert.True(bytes.Length >= 8);
        Assert.Equal((byte)'A', bytes[0]);
        Assert.Equal((byte)'G', bytes[1]);
        Assert.Equal((byte)'Z', bytes[2]);
        Assert.Equal((byte)'M', bytes[3]);
        Assert.Equal(expectedIs2D ? (ushort)1 : (ushort)0, BinaryPrimitives.ReadUInt16LittleEndian(bytes.AsSpan(6, 2)));
    }
}
