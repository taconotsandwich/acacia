// The wire forms of the engine and framework value types messages and RPCs
// send, each defined once here and mirrored by a Rust type (the fixtures in
// testdata/serialization/net/engine_references.bin and value_types.bin pin
// both sides):
//
// - EntityRef: Option<NetworkEntityId>. None (0x00) for no entity or a dead
//   one; Some (0x01) then the varint network id of a replicated entity.
// - Guid: uuid::Uuid, 16 big-endian bytes behind their varint length (0x10).
// - AssetId, which AssetRef<T> wraps: acacia_core::AssetId, a Guid on the
//   wire. The empty id is the nil UUID.
// - Color: four little-endian f32s, R, G, B then A, as [f32; 4].
// - Color32: four bytes, R, G, B then A, as [u8; 4].
// - Vector2Int and Vector3Int: zigzag varint i32s, as [i32; 2] and [i32; 3].
// - Rect: X, Y, Width then Height as f32s, as [f32; 4].
// - RectInt: X, Y, Width then Height as i32s, as [i32; 4].
// - Matrix4x4: its sixteen f32s row by row, M11 to M44, as [f32; 16].

using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Networking
{
    public ref partial struct PostcardReader
    {
        private const int UuidBytes = 16;

        /// <summary>
        /// Reads an entity by network id: the local entity with that id, or the
        /// default reference for None or an id this peer does not know.
        /// </summary>
        public EntityRef ReadEntityRef()
        {
            ulong networkId = ReadNetworkEntityId();
            return networkId == 0 ? default : Network.EntityOf(networkId);
        }

        /// <summary>Reads an <c>Option&lt;NetworkEntityId&gt;</c>, with 0 for None.</summary>
        internal ulong ReadNetworkEntityId()
        {
            if (!ReadOptionTag())
                return 0;
            ulong networkId = ReadU64();
            if (networkId == 0)
                throw new InvalidOperationException("PostcardReader: network id 0 names no entity.");
            return networkId;
        }

        /// <summary>Reads a Guid from a 16-byte big-endian UUID.</summary>
        public Guid ReadGuid()
        {
            int length = ReadSeqLen();
            if (length != UuidBytes)
                throw new InvalidOperationException(
                    "PostcardReader: a UUID is " + UuidBytes + " bytes, not " + length + "."
                );
            RequireRemaining(UuidBytes);
            Guid uuid = UuidConvert.FromBigEndian(_buffer.Slice(_position, UuidBytes));
            _position += UuidBytes;
            return uuid;
        }

        /// <summary>Reads an asset id from its UUID.</summary>
        public AssetId ReadAssetId() => new AssetId(ReadGuid());

        /// <summary>Reads a color from four f32s, each of which must be in [0, 1].</summary>
        public Color ReadColor()
        {
            float r = ReadF32();
            float g = ReadF32();
            float b = ReadF32();
            float a = ReadF32();
            return new Color(r, g, b, a);
        }

        public Color32 ReadColor32()
        {
            byte r = ReadU8();
            byte g = ReadU8();
            byte b = ReadU8();
            byte a = ReadU8();
            return new Color32(r, g, b, a);
        }

        public Vector2Int ReadVector2Int()
        {
            int x = ReadI32();
            int y = ReadI32();
            return new Vector2Int(x, y);
        }

        public Vector3Int ReadVector3Int()
        {
            int x = ReadI32();
            int y = ReadI32();
            int z = ReadI32();
            return new Vector3Int(x, y, z);
        }

        public Rect ReadRect()
        {
            float x = ReadF32();
            float y = ReadF32();
            float width = ReadF32();
            float height = ReadF32();
            return new Rect(x, y, width, height);
        }

        /// <summary>Reads a rectangle of cells, whose size must not be negative.</summary>
        public RectInt ReadRectInt()
        {
            Vector2Int position = ReadVector2Int();
            Vector2Int size = ReadVector2Int();
            return new RectInt(position, size);
        }

        public Matrix4x4 ReadMatrix4x4()
        {
            Matrix4x4 value = default;
            for (int row = 0; row < 4; row++)
            {
                for (int column = 0; column < 4; column++)
                    value[row, column] = ReadF32();
            }
            return value;
        }
    }
}
