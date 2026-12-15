using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Tests;

public class PropertyTestComponent : AcaciaScript
{
    private float _intensity;
    public int Writes { get; private set; }
    public float Intensity
    {
        get => _intensity;
        set
        {
            if (value < 0f)
                throw new ArgumentOutOfRangeException(nameof(value));
            _intensity = value;
            Writes++;
        }
    }
    public Color Tint { get; set; }
}
