using System.Collections.Generic;
using System.Numerics;
using Acacia.Engine;

namespace ScriptTestAssembly;

public partial class MathCollectionScript : AcaciaScript, IStart, IUpdate
{
    public Vector2[] Points = [new(1f, 2f), new(3f, 4f)];
    public List<Vector3> Path = [new(5f, 6f, 7f)];
    public Dictionary<Vector2, Quaternion> Rotations = new();
    public HashSet<Vector4> Seen = new();

    internal static int ObservationFlags { get; private set; }

    public void Start()
    {
        if (Points.Length == 2 && Points[0] == new Vector2(1f, 2f) &&
            Points[1] == new Vector2(3f, 4f))
        {
            ObservationFlags |= 1 << 0;
        }

        if (Path.Count == 1 && Path[0] == new Vector3(5f, 6f, 7f))
            ObservationFlags |= 1 << 1;

        Vector2 negativeZeroKey = new(-0f, 2f);
        if (Rotations.TryGetValue(negativeZeroKey, out Quaternion rotation) &&
            rotation == new Quaternion(0.1f, 0.2f, 0.3f, 0.9f))
        {
            ObservationFlags |= 1 << 2;
        }

        Rotations[negativeZeroKey] = new Quaternion(9f, 8f, 7f, 6f);
        if (Rotations.TryGetValue(negativeZeroKey, out Quaternion replacedRotation) &&
            replacedRotation == new Quaternion(9f, 8f, 7f, 6f))
        {
            ObservationFlags |= 1 << 10;
        }

        if (Rotations.Remove(negativeZeroKey))
        {
            Rotations.Add(
                new Vector2(+0f, 2f),
                new Quaternion(9f, 8f, 7f, 6f));
            ObservationFlags |= 1 << 9;
        }

        float firstNaN = BitConverter.Int32BitsToSingle(unchecked((int)0x7fc00001));
        float secondNaN = BitConverter.Int32BitsToSingle(unchecked((int)0xffc01234));
        Vector4 firstNaNValue = new(firstNaN, 7f, 8f, 9f);
        Vector4 secondNaNValue = new(secondNaN, 7f, 8f, 9f);
        if (Seen.Add(firstNaNValue) && Seen.Contains(secondNaNValue) && !Seen.Add(secondNaNValue))
            ObservationFlags |= 1 << 3;

        Points[0] = new Vector2(10f, 20f);
        Path.Add(new Vector3(8f, 9f, 10f));
    }

    public void Update()
    {
        if (Points[0] == new Vector2(10f, 20f))
            ObservationFlags |= 1 << 4;

        if (Path.Count == 2 && Path[1] == new Vector3(8f, 9f, 10f))
            ObservationFlags |= 1 << 5;

        if (Rotations.TryGetValue(new Vector2(0f, 2f), out Quaternion rotation))
        {
            ObservationFlags |= 1 << 6;
            if (rotation == new Quaternion(9f, 8f, 7f, 6f))
                ObservationFlags |= 1 << 8;
        }

        float alternateNaN = BitConverter.Int32BitsToSingle(unchecked((int)0xffc04321));
        if (Seen.Count == 2 && Seen.Contains(new Vector4(alternateNaN, 7f, 8f, 9f)))
            ObservationFlags |= 1 << 7;
    }

    internal static void ResetObservations()
    {
        ObservationFlags = 0;
    }
}
