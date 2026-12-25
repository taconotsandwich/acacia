#nullable enable

using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Lighting2D;

/// <summary>
/// A 2D directional light that illuminates the whole world from a fixed
/// direction, analogous to sunlight. <see cref="Direction"/> is the direction
/// the light travels (not the direction it faces).
///
/// Corresponds to the Rust <c>DirectionalLight2D</c> component in
/// <c>crates/acacia-light2d/src/components.rs</c>.
/// </summary>
public sealed partial class DirectionalLight2D : Component2D
{
    internal DirectionalLight2D(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    private unsafe FfiDirectionalLight2D ReadData()
    {
        FfiDirectionalLight2D data;
        ThrowIfFailed(NativeMethods.acacia_directional_light2d_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiDirectionalLight2D data)
    {
        Light2DException.ThrowIfFailed(
            NativeMethods.acacia_directional_light2d_set(Entity, (nint)(&data)),
            "Native DirectionalLight2D call failed"
        );
    }

    /// <summary>Light color, encoded in sRGB; the alpha is ignored.</summary>
    public Color Color
    {
        get
        {
            var data = ReadData();
            return new Color(data.ColorR, data.ColorG, data.ColorB);
        }
        set
        {
            var data = ReadData();
            data.ColorR = value.R;
            data.ColorG = value.G;
            data.ColorB = value.B;
            WriteData(data);
        }
    }

    /// <summary>Linear intensity multiplier.</summary>
    public float Intensity
    {
        get => ReadData().Intensity;
        set
        {
            var data = ReadData();
            data.Intensity = value;
            WriteData(data);
        }
    }

    /// <summary>Direction the light travels, of any length but 0. Default points straight down: (0, -1).</summary>
    public Vector2 Direction
    {
        get
        {
            var data = ReadData();
            return new Vector2(data.DirectionX, data.DirectionY);
        }
        set
        {
            var data = ReadData();
            data.DirectionX = value.X;
            data.DirectionY = value.Y;
            WriteData(data);
        }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native DirectionalLight2D call failed", status));
    }
}
