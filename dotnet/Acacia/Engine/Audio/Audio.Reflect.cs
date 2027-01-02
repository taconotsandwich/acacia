namespace Acacia.Engine.Audio;

public static partial class Audio
{
    /// <summary>How rooms turn into early reflections. A change takes effect on the next room update.</summary>
    public static unsafe AudioReflectSettings ReflectionSettings
    {
        get
        {
            byte enabled,
                maxOrder;
            ushort maxReflections;
            float maxDistance,
                levelDb;
            AudioInterop.Check(
                NativeMethods.acacia_audio_reflect_get_settings(
                    (IntPtr)(&enabled),
                    (IntPtr)(&maxOrder),
                    (IntPtr)(&maxReflections),
                    (IntPtr)(&maxDistance),
                    (IntPtr)(&levelDb)
                ),
                "Reflection settings read failed"
            );
            return new AudioReflectSettings
            {
                Enabled = enabled != 0,
                MaxOrder = maxOrder,
                MaxReflections = maxReflections,
                MaxDistance = maxDistance,
                LevelDb = levelDb,
            };
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            AudioGuards.RequireParameter(
                value.MaxReflections is >= 0 and <= ushort.MaxValue,
                "max_reflections",
                "must be in 0..=65535"
            );
            AudioInterop.Check(
                NativeMethods.acacia_audio_reflect_set_settings(
                    value.Enabled ? (byte)1 : (byte)0,
                    value.MaxOrder,
                    (ushort)value.MaxReflections,
                    value.MaxDistance,
                    value.LevelDb
                ),
                "Reflection settings change failed"
            );
        }
    }

    /// <summary>How sound bends through portals. A change takes effect on the next room update.</summary>
    public static unsafe AudioDiffractionSettings DiffractionSettings
    {
        get
        {
            byte maxPortals,
                shape;
            int count = NativeMethods.acacia_audio_reflect_get_diffraction(
                (IntPtr)(&maxPortals),
                (IntPtr)(&shape),
                IntPtr.Zero,
                0
            );
            if (count < 0)
                throw AudioException.Failure("Diffraction settings read failed");
            float[] values = new float[count];
            fixed (float* data = values)
            {
                int written = NativeMethods.acacia_audio_reflect_get_diffraction(
                    (IntPtr)(&maxPortals),
                    (IntPtr)(&shape),
                    (IntPtr)data,
                    count
                );
                if (written != count)
                    throw AudioException.Failure("Diffraction settings read failed");
            }
            var points = new (float Angle, float Obstruction)[count / 2];
            for (int index = 0; index < points.Length; index++)
                points[index] = (values[index * 2], values[index * 2 + 1]);
            return new AudioDiffractionSettings
            {
                MaxPortals = maxPortals,
                Points = points,
                Shape = (CurveShape)shape,
            };
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            ArgumentNullException.ThrowIfNull(value.Points, nameof(value));
            float[] values = new float[value.Points.Count * 2];
            for (int index = 0; index < value.Points.Count; index++)
                (values[index * 2], values[index * 2 + 1]) = value.Points[index];
            fixed (float* data = values)
                AudioInterop.Check(
                    NativeMethods.acacia_audio_reflect_set_diffraction(
                        value.MaxPortals,
                        (byte)value.Shape,
                        (IntPtr)data,
                        (uint)values.Length
                    ),
                    "Diffraction settings change failed"
                );
        }
    }
}
