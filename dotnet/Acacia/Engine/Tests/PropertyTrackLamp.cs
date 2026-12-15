using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Tests;

public class PropertyTrackLamp : AcaciaScript
{
    public float Intensity { get; set; }
    public Vector2 Offset { get; set; }
    public Vector3 Drift { get; set; }
    public Vector4 Channels { get; set; }
    public Quaternion Spin { get; set; }
    public Color Tint { get; set; }
    public bool Lit { get; set; }
    public int Level { get; set; }
    public PropertyTrackLampMode Mode { get; set; }
    public AssetRef<PropertyTrackGlow> Glow { get; set; }
}
