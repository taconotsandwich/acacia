#nullable enable
using Terrain3DComponent = Acacia.Engine.Terrain3D.Terrain3D;

namespace Acacia.Editor.Terrain3D;

internal sealed class Terrain3DSculptBrush
{
    private Terrain3DSculptMode _mode = Terrain3DSculptMode.Raise;
    private float _radius = 4.0f;
    private float _strength = 0.5f;
    private Terrain3DFalloff _falloff = Terrain3DFalloff.Smooth;
    private float _heightDelta = 1.0f;
    private float _targetHeight;
    private int _layerIndex;
    private bool _clearHole;
    private float _spacingFactor = 0.25f;

    internal static Terrain3DSculptBrush Current { get; } = new();

    internal event Action? Changed;

    internal Terrain3DSculptMode Mode
    {
        get => _mode;
        set
        {
            if (_mode == value)
            {
                return;
            }

            _mode = value;
            Changed?.Invoke();
        }
    }

    internal float Radius
    {
        get => _radius;
        set
        {
            if (!float.IsFinite(value) || value <= 0.0f)
            {
                throw new ArgumentOutOfRangeException(nameof(value), "Radius must be a positive finite number.");
            }

            if (_radius == value)
            {
                return;
            }

            _radius = value;
            Changed?.Invoke();
        }
    }

    internal float Strength
    {
        get => _strength;
        set
        {
            if (!float.IsFinite(value) || value < 0.0f || value > 1.0f)
            {
                throw new ArgumentOutOfRangeException(nameof(value), "Strength must be a finite number in [0, 1].");
            }

            if (_strength == value)
            {
                return;
            }

            _strength = value;
            Changed?.Invoke();
        }
    }

    internal Terrain3DFalloff Falloff
    {
        get => _falloff;
        set
        {
            if (!Enum.IsDefined(value))
            {
                throw new ArgumentOutOfRangeException(nameof(value), "Falloff must be a declared Terrain3DFalloff.");
            }

            if (_falloff == value)
            {
                return;
            }

            _falloff = value;
            Changed?.Invoke();
        }
    }

    internal float HeightDelta
    {
        get => _heightDelta;
        set
        {
            if (!float.IsFinite(value) || value <= 0.0f)
            {
                throw new ArgumentOutOfRangeException(nameof(value), "HeightDelta must be a positive finite number.");
            }

            if (_heightDelta == value)
            {
                return;
            }

            _heightDelta = value;
            Changed?.Invoke();
        }
    }

    internal float TargetHeight
    {
        get => _targetHeight;
        set
        {
            if (!float.IsFinite(value))
            {
                throw new ArgumentOutOfRangeException(nameof(value), "TargetHeight must be finite.");
            }

            if (_targetHeight == value)
            {
                return;
            }

            _targetHeight = value;
            Changed?.Invoke();
        }
    }

    internal int LayerIndex
    {
        get => _layerIndex;
        set
        {
            if (value < 0 || value >= Terrain3DComponent.MaxLayers)
            {
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    $"LayerIndex must be in [0, {Terrain3DComponent.MaxLayers})."
                );
            }

            if (_layerIndex == value)
            {
                return;
            }

            _layerIndex = value;
            Changed?.Invoke();
        }
    }

    internal bool ClearHole
    {
        get => _clearHole;
        set
        {
            if (_clearHole == value)
            {
                return;
            }

            _clearHole = value;
            Changed?.Invoke();
        }
    }

    internal float SpacingFactor
    {
        get => _spacingFactor;
        set
        {
            if (!float.IsFinite(value) || value <= 0.0f || value > 1.0f)
            {
                throw new ArgumentOutOfRangeException(nameof(value), "SpacingFactor must be finite in (0, 1].");
            }

            if (_spacingFactor == value)
            {
                return;
            }

            _spacingFactor = value;
            Changed?.Invoke();
        }
    }

    internal void Reset()
    {
        _mode = Terrain3DSculptMode.Raise;
        _radius = 4.0f;
        _strength = 0.5f;
        _falloff = Terrain3DFalloff.Smooth;
        _heightDelta = 1.0f;
        _targetHeight = 0.0f;
        _layerIndex = 0;
        _clearHole = false;
        _spacingFactor = 0.25f;
        Changed?.Invoke();
    }
}
