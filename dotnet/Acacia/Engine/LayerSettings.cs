namespace Acacia.Engine;

/// <summary>Project-wide layer names and collision matrix configuration for 3D and 2D physics.</summary>
[ProjectSettings("layers")]
public class LayerSettings : AcaciaData
{
    /// <summary>Comma-separated list of up to 32 layer names. Empty entries use no name.</summary>
    public string layer_names = "Default,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,";

    /// <summary>Bitmask collision matrix for 3D physics, one entry per layer.</summary>
    public long[] collision_matrix_3d = CreateDefaultMatrix();

    /// <summary>Bitmask collision matrix for 2D physics, one entry per layer.</summary>
    public long[] collision_matrix_2d = CreateDefaultMatrix();

    private static long[] CreateDefaultMatrix()
    {
        var matrix = new long[32];
        for (int i = 0; i < 32; i++)
            matrix[i] = 0xFFFFFFFF;
        return matrix;
    }
}
