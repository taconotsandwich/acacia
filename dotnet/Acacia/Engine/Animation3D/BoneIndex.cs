#nullable enable

namespace Acacia.Engine.Animation3D;

public readonly record struct BoneIndex(ushort Value)
{
    public static implicit operator BoneIndex(ushort value) => new(value);

    internal static bool TryFromNative(int value, out BoneIndex bone)
    {
        bone = default;
        if (value == -1)
            return false;
        if (value < 0 || value > ushort.MaxValue)
            throw new InvalidOperationException($"Skeleton bone index returned invalid value {value}.");
        bone = new BoneIndex((ushort)value);
        return true;
    }
}
