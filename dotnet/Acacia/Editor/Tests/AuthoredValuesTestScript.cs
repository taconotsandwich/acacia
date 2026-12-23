using System.Numerics;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Editor.Tests;

/// <summary>The script the authored value tests read; abstract, so nothing registers it.</summary>
public abstract class AuthoredValuesTestScript : AcaciaScript
{
    public float Speed;
    public double Weight;
    public Vector2 Offset;
    public Quaternion Turn;
    public Color Tint;
    public AuthoredValuesMode Mode;
    public AuthoredValuesLayers Layers;
    public RenderLayerMask Mask;
}
