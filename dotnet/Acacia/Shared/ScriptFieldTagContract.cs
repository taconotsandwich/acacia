namespace Acacia.Shared
{
    /// <summary>
    /// Wire and metadata tags for serialized script fields and dynamic collections shared
    /// across SourceGenerator, Weaver, and Engine.
    /// </summary>
    internal static class ScriptFieldTagContract
    {
        internal const byte F32 = 0;
        internal const byte I32 = 1;
        internal const byte Bool = 2;
        internal const byte F64 = 3;
        internal const byte I64 = 4;
        internal const byte I16 = 5;
        internal const byte U32 = 6;
        internal const byte U64 = 7;
        internal const byte Vector2 = 8;
        internal const byte Vector3 = 9;
        internal const byte Vector4 = 10;
        internal const byte Quaternion = 11;
        internal const byte U8 = 12;
        internal const byte String = 13;
        internal const byte I8 = 14;
        internal const byte U16 = 15;
        internal const byte Char = 16;
        internal const byte AssetRef = 17;
        internal const byte WorldRef = 18;
        internal const byte Aggregate = 19;
        internal const byte ReferenceRid = 20;

        internal const byte MaxCoreValueTag = U8;
        internal const byte FirstExtendedValueTag = I8;
        internal const byte LastExtendedValueTag = Char;
        internal const byte MaxDynamicScalarTag = Char;

        internal const int DynamicScalarKind = 0;
        internal const int DynamicArrayKind = 1;
        internal const int DynamicListKind = 2;
        internal const int DynamicDictionaryKind = 3;
        internal const int DynamicSetKind = 4;

        internal const byte WovenArrayTableTag = 240;
        internal const byte WovenListTableTag = 241;
        internal const byte WovenDictionaryTableTag = 242;
        internal const byte WovenSetTableTag = 243;

        internal static bool IsValueTag(byte tag) =>
            tag <= MaxCoreValueTag || (tag >= FirstExtendedValueTag && tag <= LastExtendedValueTag);

        internal static bool IsDynamicScalarTag(byte tag) => tag <= MaxDynamicScalarTag;

        internal static byte WovenTableTagForDynamicKind(int kind) =>
            kind switch
            {
                DynamicArrayKind => WovenArrayTableTag,
                DynamicListKind => WovenListTableTag,
                DynamicDictionaryKind => WovenDictionaryTableTag,
                DynamicSetKind => WovenSetTableTag,
                _ => 0,
            };

        internal static bool TryGetFixedLayout(byte tag, out int size, out int align)
        {
            switch (tag)
            {
                case Bool:
                case U8:
                case I8:
                    size = 1;
                    align = 1;
                    return true;
                case I16:
                case U16:
                case Char:
                    size = 2;
                    align = 2;
                    return true;
                case F32:
                case I32:
                case U32:
                    size = 4;
                    align = 4;
                    return true;
                case Vector2:
                    size = 8;
                    align = 4;
                    return true;
                case F64:
                case I64:
                case U64:
                case ReferenceRid:
                    size = 8;
                    align = 8;
                    return true;
                case Vector3:
                    size = 12;
                    align = 4;
                    return true;
                case Vector4:
                case Quaternion:
                    size = 16;
                    align = 4;
                    return true;
                case AssetRef:
                case WorldRef:
                    size = 16;
                    align = 1;
                    return true;
                default:
                    size = 0;
                    align = 0;
                    return false;
            }
        }

        internal static bool TryGetWireFixedWidth(byte tag, out int width)
        {
            if (tag == ReferenceRid)
            {
                width = 0;
                return false;
            }

            return TryGetFixedLayout(tag, out width, out _);
        }

        /// <summary>
        /// True for the full name of an Acacia.Engine mask type that a script field stores
        /// under <see cref="U32"/>, in the slot and with the descriptor of a <c>uint</c>
        /// field. Each is a readonly record struct whose one member is <c>uint Value</c>,
        /// so its bytes are that uint's. Callers also check that the type comes from the
        /// Acacia.Engine assembly.
        /// </summary>
        internal static bool IsU32MaskTypeName(string fullName) =>
            fullName
                is "Acacia.Engine.Rendering.RenderLayerMask"
                    or "Acacia.Engine.Physics.PhysicsLayerMask"
                    or "Acacia.Engine.Zones.ZoneLayerMask"
                    or "Acacia.Engine.Cameras.CameraChannel";
    }
}
