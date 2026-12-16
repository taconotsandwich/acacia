#nullable enable

namespace Acacia.Engine.Gizmos;

/// <summary>RAII scope guard restoring style or transform state on <see cref="Gizmos3D"/>.</summary>
public readonly struct GizmoScope3D : IDisposable
{
    private readonly GizmoCommandWriter? _writer;
    private readonly ulong _token;
    private readonly bool _isStyle;

    internal GizmoScope3D(GizmoCommandWriter writer, ulong token, bool isStyle)
    {
        _writer = writer;
        _token = token;
        _isStyle = isStyle;
    }

    public void Dispose() => _writer?.PopScope(_token, _isStyle);
}
