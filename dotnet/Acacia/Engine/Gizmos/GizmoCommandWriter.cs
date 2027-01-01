#nullable enable

using System.Buffers.Binary;
using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Gizmos;

/// <summary>Little-endian binary encoder matching crates/acacia-gizmos/src/codec.rs ("AGZM").</summary>
internal sealed partial class GizmoCommandWriter
{
    internal const int HeaderSize = 8;
    internal const int MaxStackDepth = 64;
    internal const int MaxCommandElements = 262_144;
    private const ushort StreamVersion = 0;

    private readonly bool _is2D;
    private readonly List<GizmoStyle> _styleStack = new() { GizmoStyle.Default };
    private readonly List<ulong> _styleTokens = new() { 0 };
    private readonly List<ulong> _matrixTokens = new();
    private byte[] _buffer = new byte[512];
    private int _length;
    private ulong _nextToken = 1;
    private bool _hasPrimitives;

    internal GizmoCommandWriter(bool is2D)
    {
        _is2D = is2D;
        WriteHeader();
    }

    internal bool IsEmpty => !_hasPrimitives;

    internal GizmoStyle CurrentStyle => _styleStack[_styleStack.Count - 1];

    internal int StyleDepth => _styleStack.Count - 1;

    internal int MatrixDepth => _matrixTokens.Count;

    internal void Clear()
    {
        _styleStack.Clear();
        _styleStack.Add(GizmoStyle.Default);
        _styleTokens.Clear();
        _styleTokens.Add(0);
        _matrixTokens.Clear();
        _hasPrimitives = false;
        WriteHeader();
    }

    internal ulong PushStyle(GizmoStyle style, bool trackToken = false)
    {
        if (StyleDepth >= MaxStackDepth)
            throw new InvalidOperationException($"Gizmo style stack exceeded maximum depth ({MaxStackDepth}).");
        RequireValidStyle(style);
        ulong token = trackToken ? AllocateToken() : 0;
        WriteByte((byte)GizmoOpcode.PushStyle);
        WriteColor(style.Color);
        WriteSingle(MathF.Max(style.LineWidthPx, 0.25f));
        WriteByte(style.DepthMode.Tag);
        WriteByte((byte)style.LineStyle);
        WriteByte((byte)style.Join);
        WriteByte((byte)style.Cap);
        WriteSingle(MathF.Max(style.DashPeriodPx, 1f));
        WriteSingle(style.DurationSeconds);
        WriteSingle(style.DepthMode.OccludedAlpha ?? 1f);
        WriteUInt16(style.Group.Value);
        WriteUInt32(style.LayerMask.Value);
        _styleStack.Add(style);
        _styleTokens.Add(token);
        return token;
    }

    internal bool PopStyle()
    {
        if (_styleStack.Count <= 1)
            return false;
        WriteByte((byte)GizmoOpcode.PopStyle);
        int last = _styleStack.Count - 1;
        _styleStack.RemoveAt(last);
        _styleTokens.RemoveAt(last);
        return true;
    }

    internal ulong PushMatrix(Matrix3x2 matrix, bool trackToken = false) =>
        PushMatrix(new Matrix4x4(matrix), trackToken);

    internal ulong PushMatrix(Matrix4x4 matrix, bool trackToken = false)
    {
        if (MatrixDepth >= MaxStackDepth)
            throw new InvalidOperationException($"Gizmo matrix stack exceeded maximum depth ({MaxStackDepth}).");
        RequireFinite(matrix, nameof(matrix));
        ulong token = trackToken ? AllocateToken() : 0;
        WriteByte((byte)GizmoOpcode.PushMatrix);
        WriteMatrix(matrix);
        _matrixTokens.Add(token);
        return token;
    }

    internal bool PopMatrix()
    {
        if (_matrixTokens.Count == 0)
            return false;
        WriteByte((byte)GizmoOpcode.PopMatrix);
        _matrixTokens.RemoveAt(_matrixTokens.Count - 1);
        return true;
    }

    internal void PopScope(ulong token, bool isStyle)
    {
        if (token == 0)
            return;
        List<ulong> tokens = isStyle ? _styleTokens : _matrixTokens;
        int floor = isStyle ? 1 : 0;
        for (int i = tokens.Count - 1; i >= floor; i--)
        {
            if (tokens[i] != token)
                continue;
            int pops = tokens.Count - i;
            for (int p = 0; p < pops; p++)
            {
                if (isStyle)
                    PopStyle();
                else
                    PopMatrix();
            }
            return;
        }
    }

    internal void CloseOpenScopes()
    {
        while (PopMatrix()) { }
        while (PopStyle()) { }
    }

    internal ReadOnlySpan<byte> GetBodySpan()
    {
        if (StyleDepth != 0 || MatrixDepth != 0)
            throw new InvalidOperationException("Retained gizmo has an unclosed style or matrix scope.");
        return new ReadOnlySpan<byte>(_buffer, HeaderSize, _length - HeaderSize);
    }

    internal void WriteStamp(Matrix4x4 pose, GizmoCommandWriter recorded)
    {
        RequireFinite(pose, nameof(pose));
        ReadOnlySpan<byte> body = recorded.GetBodySpan();
        if (recorded.IsEmpty)
            return;
        WriteByte((byte)GizmoOpcode.Stamp);
        WriteMatrix(pose);
        WriteUInt32((uint)body.Length);
        EnsureCapacity(body.Length);
        body.CopyTo(_buffer.AsSpan(_length));
        _length += body.Length;
        _hasPrimitives = true;
    }

    /// <summary>The whole stream of a recording with every scope closed; empty when it draws nothing.</summary>
    internal ReadOnlySpan<byte> GetRecording()
    {
        ReadOnlySpan<byte> body = GetBodySpan();
        return IsEmpty ? default : new ReadOnlySpan<byte>(_buffer, 0, HeaderSize + body.Length);
    }

    internal byte[] CopyStreamAndReset()
    {
        CloseOpenScopes();
        byte[] copy = _buffer.AsSpan(0, _length).ToArray();
        Clear();
        return copy;
    }

    internal void FlushToNative()
    {
        if (_length <= HeaderSize)
        {
            Clear();
            return;
        }
        try
        {
            CloseOpenScopes();
            unsafe
            {
                fixed (byte* ptr = _buffer)
                {
                    StatusCode status = _is2D
                        ? NativeMethods.acacia_gizmos2d_submit_batch((IntPtr)ptr, (UIntPtr)_length)
                        : NativeMethods.acacia_gizmos3d_submit_batch((IntPtr)ptr, (UIntPtr)_length);
                    NativeErrors.ThrowIfFailed(status, _is2D ? "Gizmos2D.Flush failed" : "Gizmos3D.Flush failed");
                }
            }
        }
        finally
        {
            Clear();
        }
    }

    internal void WriteLine2D(Vector2 a, Vector2 b, Color color)
    {
        RequireFinite(a, nameof(a));
        RequireFinite(b, nameof(b));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Line2D);
        WriteVec2(a);
        WriteVec2(b);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteTriangle2D(Vector2 a, Vector2 b, Vector2 c, Color color)
    {
        RequireFinite(a, nameof(a));
        RequireFinite(b, nameof(b));
        RequireFinite(c, nameof(c));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Triangle2D);
        WriteVec2(a);
        WriteVec2(b);
        WriteVec2(c);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteRay2D(Vector2 origin, Vector2 direction, Color color)
    {
        RequireFinite(origin, nameof(origin));
        RequireFinite(direction, nameof(direction));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Ray2D);
        WriteVec2(origin);
        WriteVec2(direction);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WritePolyline2D(ReadOnlySpan<Vector2> points, bool closed, Color color)
    {
        RequireElementCount(points.Length, nameof(points));
        RequireFiniteAll(points, nameof(points));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Polyline2D);
        WriteByte(closed ? (byte)1 : (byte)0);
        WriteUInt32((uint)points.Length);
        for (int i = 0; i < points.Length; i++)
            WriteVec2(points[i]);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteCircle2D(Vector2 center, float radius, bool filled, Color color)
    {
        RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)(filled ? GizmoOpcode.CircleFilled2D : GizmoOpcode.Circle2D));
        WriteVec2(center);
        WriteSingle(radius);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteArcOrSector2D(
        Vector2 center,
        float radius,
        float startAngleRad,
        float sweepRad,
        bool filled,
        Color color
    )
    {
        RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius));
        RuntimeReferenceGuards.RequireFinite(startAngleRad, nameof(startAngleRad));
        RuntimeReferenceGuards.RequireFinite(sweepRad, nameof(sweepRad));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)(filled ? GizmoOpcode.Sector2D : GizmoOpcode.Arc2D));
        WriteVec2(center);
        WriteSingle(radius);
        WriteSingle(startAngleRad);
        WriteSingle(sweepRad);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteAnnulus2D(
        Vector2 center,
        float innerRadius,
        float outerRadius,
        float startAngleRad,
        float sweepRad,
        Color color
    )
    {
        RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireNonNegative(innerRadius, nameof(innerRadius));
        RuntimeReferenceGuards.RequireNonNegative(outerRadius, nameof(outerRadius));
        RuntimeReferenceGuards.RequireFinite(startAngleRad, nameof(startAngleRad));
        RuntimeReferenceGuards.RequireFinite(sweepRad, nameof(sweepRad));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Annulus2D);
        WriteVec2(center);
        WriteSingle(innerRadius);
        WriteSingle(outerRadius);
        WriteSingle(startAngleRad);
        WriteSingle(sweepRad);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteRect2D(Vector2 center, Vector2 size, float angleRad, bool filled, Color color)
    {
        RequireFinite(center, nameof(center));
        RequireNonNegative(size, nameof(size));
        RuntimeReferenceGuards.RequireFinite(angleRad, nameof(angleRad));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)(filled ? GizmoOpcode.RectFilled2D : GizmoOpcode.Rect2D));
        WriteVec2(center);
        WriteVec2(size);
        WriteSingle(angleRad);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteAabb2D(Rect bounds, Color color)
    {
        RequireFinite(bounds.Min, nameof(bounds));
        RequireFinite(bounds.Max, nameof(bounds));
        RequireValidColor(color, nameof(color));
        if (bounds.Min.X > bounds.Max.X || bounds.Min.Y > bounds.Max.Y)
            return;
        WriteRect2D((bounds.Min + bounds.Max) * 0.5f, bounds.Max - bounds.Min, 0f, false, color);
    }

    internal void WriteCapsule2D(Vector2 center, float radius, float halfHeight, float angleRad, Color color)
    {
        RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius));
        RuntimeReferenceGuards.RequireNonNegative(halfHeight, nameof(halfHeight));
        RuntimeReferenceGuards.RequireFinite(angleRad, nameof(angleRad));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Capsule2D);
        WriteVec2(center);
        WriteSingle(radius);
        WriteSingle(halfHeight);
        WriteSingle(angleRad);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WritePolygon2D(ReadOnlySpan<Vector2> points, bool filled, Color color)
    {
        RequireElementCount(points.Length, nameof(points));
        RequireFiniteAll(points, nameof(points));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Polygon2D);
        WriteUInt32((uint)points.Length);
        for (int i = 0; i < points.Length; i++)
            WriteVec2(points[i]);
        WriteByte(filled ? (byte)1 : (byte)0);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteArrow2D(Vector2 start, Vector2 end, float headSize, Color color)
    {
        RequireFinite(start, nameof(start));
        RequireFinite(end, nameof(end));
        RuntimeReferenceGuards.RequireNonNegative(headSize, nameof(headSize));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Arrow2D);
        WriteVec2(start);
        WriteVec2(end);
        WriteSingle(headSize);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteCross2D(Vector2 center, float size, Color color)
    {
        RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireNonNegative(size, nameof(size));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Cross2D);
        WriteVec2(center);
        WriteSingle(size);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteMarker2D(Vector2 position, float sizePx, GizmoMarkerShape shape, Color color)
    {
        RequireFinite(position, nameof(position));
        RuntimeReferenceGuards.RequirePositive(sizePx, nameof(sizePx));
        EnumGuards.ThrowIfUndefined(shape, nameof(shape));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Marker2D);
        WriteVec2(position);
        WriteSingle(sizePx);
        WriteByte((byte)shape);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteGrid2D(Vector2 center, Vector2 cellSize, int cellsX, int cellsY, Color color)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(cellsX);
        ArgumentOutOfRangeException.ThrowIfNegative(cellsY);
        RequireFinite(center, nameof(center));
        RequireNonNegative(cellSize, nameof(cellSize));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Grid2D);
        WriteVec2(center);
        WriteVec2(cellSize);
        WriteUInt32((uint)cellsX);
        WriteUInt32((uint)cellsY);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteBezier2D(Vector2 p0, Vector2 p1, Vector2 p2, Vector2 p3, int segments, Color color)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(segments);
        RequireFinite(p0, nameof(p0));
        RequireFinite(p1, nameof(p1));
        RequireFinite(p2, nameof(p2));
        RequireFinite(p3, nameof(p3));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Bezier2D);
        WriteVec2(p0);
        WriteVec2(p1);
        WriteVec2(p2);
        WriteVec2(p3);
        WriteUInt32((uint)segments);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteAxes2D(NodePose2D pose, float size)
    {
        RuntimeReferenceGuards.RequireNodePose(pose, nameof(pose));
        RuntimeReferenceGuards.RequireNonNegative(size, nameof(size));
        WriteByte((byte)GizmoOpcode.Axes2D);
        WriteVec2(pose.Position);
        WriteSingle(pose.Rotation);
        WriteSingle(size);
        _hasPrimitives = true;
    }

    internal void WriteLine3D(Vector3 a, Vector3 b, Color color)
    {
        RequireFinite(a, nameof(a));
        RequireFinite(b, nameof(b));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Line3D);
        WriteVec3(a);
        WriteVec3(b);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteTriangle3D(Vector3 a, Vector3 b, Vector3 c, Color color)
    {
        RequireFinite(a, nameof(a));
        RequireFinite(b, nameof(b));
        RequireFinite(c, nameof(c));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Triangle3D);
        WriteVec3(a);
        WriteVec3(b);
        WriteVec3(c);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteRay3D(Vector3 origin, Vector3 direction, Color color)
    {
        RequireFinite(origin, nameof(origin));
        RequireFinite(direction, nameof(direction));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Ray3D);
        WriteVec3(origin);
        WriteVec3(direction);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WritePolyline3D(ReadOnlySpan<Vector3> points, bool closed, Color color)
    {
        RequireElementCount(points.Length, nameof(points));
        RequireFiniteAll(points, nameof(points));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Polyline3D);
        WriteByte(closed ? (byte)1 : (byte)0);
        WriteUInt32((uint)points.Length);
        for (int i = 0; i < points.Length; i++)
            WriteVec3(points[i]);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteCircle3D(Vector3 center, Vector3 normal, float radius, bool filled, Color color)
    {
        RequireFinite(center, nameof(center));
        RequireFinite(normal, nameof(normal));
        RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)(filled ? GizmoOpcode.CircleFilled3D : GizmoOpcode.Circle3D));
        WriteVec3(center);
        WriteVec3(normal);
        WriteSingle(radius);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteArcOrSector3D(
        Vector3 center,
        Vector3 normal,
        Vector3 startDirection,
        float radius,
        float sweepRad,
        bool filled,
        Color color
    )
    {
        RequireFinite(center, nameof(center));
        RequireFinite(normal, nameof(normal));
        RequireFinite(startDirection, nameof(startDirection));
        RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius));
        RuntimeReferenceGuards.RequireFinite(sweepRad, nameof(sweepRad));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)(filled ? GizmoOpcode.Sector3D : GizmoOpcode.Arc3D));
        WriteVec3(center);
        WriteVec3(normal);
        WriteVec3(startDirection);
        WriteSingle(radius);
        WriteSingle(sweepRad);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteBox3D(NodePose3D pose, Vector3 size, bool filled, Color color)
    {
        RuntimeReferenceGuards.RequireNodePose(pose, nameof(pose));
        RequireNonNegative(size, nameof(size));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)(filled ? GizmoOpcode.Box3D : GizmoOpcode.WireBox3D));
        WriteVec3(pose.Position);
        WriteQuat(pose.Rotation);
        WriteVec3(size * pose.Scale);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteAabb3D(Aabb3D bounds, Color color)
    {
        RequireFinite(bounds.Min, nameof(bounds));
        RequireFinite(bounds.Max, nameof(bounds));
        RequireValidColor(color, nameof(color));
        if (bounds.Min.X > bounds.Max.X || bounds.Min.Y > bounds.Max.Y || bounds.Min.Z > bounds.Max.Z)
            return;
        WriteBox3D(
            new NodePose3D((bounds.Min + bounds.Max) * 0.5f, Quaternion.Identity, Vector3.One),
            bounds.Max - bounds.Min,
            false,
            color
        );
    }

    internal void WriteSphere3D(Vector3 center, float radius, bool filled, Color color)
    {
        RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)(filled ? GizmoOpcode.Sphere3D : GizmoOpcode.WireSphere3D));
        WriteVec3(center);
        WriteSingle(radius);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteCapsuleOrCylinder3D(
        NodePose3D pose,
        float radius,
        float halfHeight,
        bool isCylinder,
        Color color
    )
    {
        RuntimeReferenceGuards.RequireNodePose(pose, nameof(pose));
        RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius));
        RuntimeReferenceGuards.RequireNonNegative(halfHeight, nameof(halfHeight));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)(isCylinder ? GizmoOpcode.Cylinder3D : GizmoOpcode.Capsule3D));
        WriteVec3(pose.Position);
        WriteQuat(pose.Rotation);
        WriteSingle(radius);
        WriteSingle(halfHeight);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteCone3D(Vector3 apex, Vector3 direction, float length, float angleRad, Color color)
    {
        RequireFinite(apex, nameof(apex));
        RequireFinite(direction, nameof(direction));
        RuntimeReferenceGuards.RequireNonNegative(length, nameof(length));
        RuntimeReferenceGuards.RequireNonNegative(angleRad, nameof(angleRad));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Cone3D);
        WriteVec3(apex);
        WriteVec3(direction);
        WriteSingle(length);
        WriteSingle(angleRad);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteFrustum3D(Frustum frustum, Color color)
    {
        RequirePlane(frustum.Left, nameof(frustum));
        RequirePlane(frustum.Right, nameof(frustum));
        RequirePlane(frustum.Bottom, nameof(frustum));
        RequirePlane(frustum.Top, nameof(frustum));
        RequirePlane(frustum.Near, nameof(frustum));
        RequirePlane(frustum.Far, nameof(frustum));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Frustum3D);
        WritePlane(frustum.Left);
        WritePlane(frustum.Right);
        WritePlane(frustum.Bottom);
        WritePlane(frustum.Top);
        WritePlane(frustum.Near);
        WritePlane(frustum.Far);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WritePlane3D(Vector3 point, Vector3 normal, float size, Color color)
    {
        RequireFinite(point, nameof(point));
        RequireFinite(normal, nameof(normal));
        RuntimeReferenceGuards.RequireNonNegative(size, nameof(size));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Plane3D);
        WriteVec3(point);
        WriteVec3(normal);
        WriteSingle(size);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WritePlane3D(Plane plane, float size, Color color)
    {
        RequirePlane(plane, nameof(plane));
        float lenSq = plane.Normal.LengthSquared();
        Vector3 unitNormal = lenSq > 1e-12f ? plane.Normal / MathF.Sqrt(lenSq) : Vector3.UnitY;
        Vector3 point = lenSq > 1e-12f ? plane.Normal * (-plane.D / lenSq) : Vector3.Zero;
        WritePlane3D(point, unitNormal, size, color);
    }

    internal void WriteArrow3D(Vector3 start, Vector3 end, float headSize, Color color)
    {
        RequireFinite(start, nameof(start));
        RequireFinite(end, nameof(end));
        RuntimeReferenceGuards.RequireNonNegative(headSize, nameof(headSize));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Arrow3D);
        WriteVec3(start);
        WriteVec3(end);
        WriteSingle(headSize);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteCross3D(Vector3 center, float size, Color color)
    {
        RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireNonNegative(size, nameof(size));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Cross3D);
        WriteVec3(center);
        WriteSingle(size);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteMarker3D(Vector3 position, float sizePx, GizmoMarkerShape shape, Color color)
    {
        RequireFinite(position, nameof(position));
        RuntimeReferenceGuards.RequirePositive(sizePx, nameof(sizePx));
        EnumGuards.ThrowIfUndefined(shape, nameof(shape));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Marker3D);
        WriteVec3(position);
        WriteSingle(sizePx);
        WriteByte((byte)shape);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteGrid3D(Vector3 origin, Vector3 normal, Vector2 cellSize, int cellsX, int cellsY, Color color)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(cellsX);
        ArgumentOutOfRangeException.ThrowIfNegative(cellsY);
        RequireFinite(origin, nameof(origin));
        RequireFinite(normal, nameof(normal));
        RequireNonNegative(cellSize, nameof(cellSize));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Grid3D);
        WriteVec3(origin);
        WriteVec3(normal);
        WriteVec2(cellSize);
        WriteUInt32((uint)cellsX);
        WriteUInt32((uint)cellsY);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteBezier3D(Vector3 p0, Vector3 p1, Vector3 p2, Vector3 p3, int segments, Color color)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(segments);
        RequireFinite(p0, nameof(p0));
        RequireFinite(p1, nameof(p1));
        RequireFinite(p2, nameof(p2));
        RequireFinite(p3, nameof(p3));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)GizmoOpcode.Bezier3D);
        WriteVec3(p0);
        WriteVec3(p1);
        WriteVec3(p2);
        WriteVec3(p3);
        WriteUInt32((uint)segments);
        WriteColor(color);
        _hasPrimitives = true;
    }

    internal void WriteAxes3D(NodePose3D pose, float size)
    {
        RuntimeReferenceGuards.RequireNodePose(pose, nameof(pose));
        RuntimeReferenceGuards.RequireNonNegative(size, nameof(size));
        WriteByte((byte)GizmoOpcode.Axes3D);
        WriteVec3(pose.Position);
        WriteQuat(pose.Rotation);
        WriteSingle(size);
        _hasPrimitives = true;
    }

    internal void WriteMesh3D(ReadOnlySpan<Vector3> vertices, ReadOnlySpan<uint> indices, bool filled, Color color)
    {
        RequireElementCount(vertices.Length, nameof(vertices));
        RequireElementCount(indices.Length, nameof(indices));
        RequireFiniteAll(vertices, nameof(vertices));
        RequireValidColor(color, nameof(color));
        WriteByte((byte)(filled ? GizmoOpcode.Mesh3D : GizmoOpcode.WireMesh3D));
        WriteUInt32((uint)vertices.Length);
        for (int i = 0; i < vertices.Length; i++)
            WriteVec3(vertices[i]);
        WriteUInt32((uint)indices.Length);
        for (int i = 0; i < indices.Length; i++)
            WriteUInt32(indices[i]);
        WriteColor(color);
        _hasPrimitives = true;
    }

    /// <summary>
    /// Encodes an icon of <paramref name="texture"/> as its C ABI fields: kind byte, handle and
    /// big-endian asset id. An empty texture records nothing.
    /// </summary>
    internal unsafe void WriteIcon(Vector3 position, TextureRef texture, float sizePx, Color tint)
    {
        RequireFinite(position, nameof(position));
        RuntimeReferenceGuards.RequirePositive(sizePx, nameof(sizePx));
        RequireValidColor(tint, nameof(tint));
        if (texture.IsEmpty)
            return;
        FfiTextureRef wire = texture.ToFfi();
        WriteByte((byte)GizmoOpcode.Icon);
        WriteVec3(position);
        WriteByte(wire.Kind);
        WriteUInt64(wire.Handle);
        EnsureCapacity(16);
        new ReadOnlySpan<byte>(wire.AssetId, 16).CopyTo(_buffer.AsSpan(_length, 16));
        _length += 16;
        WriteSingle(sizePx);
        WriteColor(tint);
        _hasPrimitives = true;
    }

    internal void WriteLabel(Vector3 position, string text, float fontSizePx, Color color)
    {
        RequireFinite(position, nameof(position));
        ArgumentNullException.ThrowIfNull(text);
        RuntimeReferenceGuards.RequirePositive(fontSizePx, nameof(fontSizePx));
        RequireValidColor(color, nameof(color));
        byte[] utf8 = RuntimeReferenceGuards.GetUtf8Bytes(text, nameof(text));
        RequireElementCount(utf8.Length, nameof(text));
        WriteByte((byte)GizmoOpcode.Label);
        WriteVec3(position);
        WriteSingle(fontSizePx);
        WriteColor(color);
        WriteUInt32((uint)utf8.Length);
        EnsureCapacity(utf8.Length);
        utf8.CopyTo(_buffer, _length);
        _length += utf8.Length;
        _hasPrimitives = true;
    }

    internal static Matrix4x4 Pose3DToMatrix(NodePose3D pose)
    {
        RuntimeReferenceGuards.RequireNodePose(pose, nameof(pose));
        Quaternion q =
            pose.Rotation.LengthSquared() > 1e-8f ? Quaternion.Normalize(pose.Rotation) : Quaternion.Identity;
        return Matrix4x4.CreateScale(pose.Scale)
            * Matrix4x4.CreateFromQuaternion(q)
            * Matrix4x4.CreateTranslation(pose.Position);
    }

    private ulong AllocateToken()
    {
        if (_nextToken == 0)
            _nextToken = 1;
        return _nextToken++;
    }

    private void WriteHeader()
    {
        _buffer[0] = (byte)'A';
        _buffer[1] = (byte)'G';
        _buffer[2] = (byte)'Z';
        _buffer[3] = (byte)'M';
        BinaryPrimitives.WriteUInt16LittleEndian(_buffer.AsSpan(4, 2), StreamVersion);
        BinaryPrimitives.WriteUInt16LittleEndian(_buffer.AsSpan(6, 2), _is2D ? (ushort)1 : (ushort)0);
        _length = HeaderSize;
    }

    private void EnsureCapacity(int extraBytes)
    {
        int needed = checked(_length + extraBytes);
        if (needed <= _buffer.Length)
            return;
        int nextSize = _buffer.Length;
        while (nextSize < needed)
            nextSize = checked(nextSize * 2);
        Array.Resize(ref _buffer, nextSize);
    }

    private void WriteByte(byte v)
    {
        EnsureCapacity(1);
        _buffer[_length++] = v;
    }

    private void WriteUInt16(ushort v)
    {
        EnsureCapacity(2);
        BinaryPrimitives.WriteUInt16LittleEndian(_buffer.AsSpan(_length, 2), v);
        _length += 2;
    }

    private void WriteUInt32(uint v)
    {
        EnsureCapacity(4);
        BinaryPrimitives.WriteUInt32LittleEndian(_buffer.AsSpan(_length, 4), v);
        _length += 4;
    }

    private void WriteUInt64(ulong v)
    {
        EnsureCapacity(8);
        BinaryPrimitives.WriteUInt64LittleEndian(_buffer.AsSpan(_length, 8), v);
        _length += 8;
    }

    private void WriteSingle(float v)
    {
        EnsureCapacity(4);
        BinaryPrimitives.WriteSingleLittleEndian(_buffer.AsSpan(_length, 4), v);
        _length += 4;
    }

    private void WriteVec2(Vector2 v)
    {
        EnsureCapacity(8);
        WriteSingle(v.X);
        WriteSingle(v.Y);
    }

    private void WriteVec3(Vector3 v)
    {
        EnsureCapacity(12);
        WriteSingle(v.X);
        WriteSingle(v.Y);
        WriteSingle(v.Z);
    }

    private void WriteQuat(Quaternion q)
    {
        EnsureCapacity(16);
        WriteSingle(q.X);
        WriteSingle(q.Y);
        WriteSingle(q.Z);
        WriteSingle(q.W);
    }

    private void WritePlane(Plane plane)
    {
        WriteVec3(plane.Normal);
        WriteSingle(plane.D);
    }

    private void WriteColor(Color c)
    {
        EnsureCapacity(16);
        WriteSingle(c.R);
        WriteSingle(c.G);
        WriteSingle(c.B);
        WriteSingle(c.A);
    }

    private void WriteMatrix(Matrix4x4 m)
    {
        EnsureCapacity(64);
        WriteSingle(m.M11);
        WriteSingle(m.M12);
        WriteSingle(m.M13);
        WriteSingle(m.M14);
        WriteSingle(m.M21);
        WriteSingle(m.M22);
        WriteSingle(m.M23);
        WriteSingle(m.M24);
        WriteSingle(m.M31);
        WriteSingle(m.M32);
        WriteSingle(m.M33);
        WriteSingle(m.M34);
        WriteSingle(m.M41);
        WriteSingle(m.M42);
        WriteSingle(m.M43);
        WriteSingle(m.M44);
    }
}
