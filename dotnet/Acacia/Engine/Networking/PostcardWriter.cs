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
    public ref partial struct PostcardWriter
    {
        private const int UuidBytes = 16;

        /// <summary>Writes an entity as the network id of its replicated identity.</summary>
        public void WriteEntityRef(EntityRef value) => WriteNetworkEntityId(Network.NetworkIdOf(value));

        /// <summary>Writes a network id as <c>Option&lt;NetworkEntityId&gt;</c>: 0 is None.</summary>
        internal void WriteNetworkEntityId(ulong networkId)
        {
            WriteOptionTag(networkId != 0);
            if (networkId != 0)
                WriteU64(networkId);
        }

        /// <summary>Writes a Guid as a 16-byte big-endian UUID.</summary>
        public void WriteGuid(Guid value)
        {
            WriteSeqLen(UuidBytes);
            EnsureCapacity(UuidBytes);
            UuidConvert.ToBigEndian(value, _buffer.AsSpan(_position, UuidBytes));
            _position += UuidBytes;
        }

        /// <summary>Writes an asset id as its UUID.</summary>
        public void WriteAssetId(AssetId value) => WriteGuid(value.Value);

        /// <summary>Writes a color as four f32s, R, G, B then A.</summary>
        public void WriteColor(Color value)
        {
            WriteF32(value.R);
            WriteF32(value.G);
            WriteF32(value.B);
            WriteF32(value.A);
        }

        /// <summary>Writes a color as four bytes, R, G, B then A.</summary>
        public void WriteColor32(Color32 value)
        {
            WriteU8(value.R);
            WriteU8(value.G);
            WriteU8(value.B);
            WriteU8(value.A);
        }

        public void WriteVector2Int(Vector2Int value)
        {
            WriteI32(value.X);
            WriteI32(value.Y);
        }

        public void WriteVector3Int(Vector3Int value)
        {
            WriteI32(value.X);
            WriteI32(value.Y);
            WriteI32(value.Z);
        }

        /// <summary>Writes a rectangle as X, Y, Width then Height.</summary>
        public void WriteRect(Rect value)
        {
            WriteF32(value.X);
            WriteF32(value.Y);
            WriteF32(value.Width);
            WriteF32(value.Height);
        }

        /// <summary>Writes a rectangle of cells as X, Y, Width then Height.</summary>
        public void WriteRectInt(RectInt value)
        {
            WriteI32(value.Position.X);
            WriteI32(value.Position.Y);
            WriteI32(value.Size.X);
            WriteI32(value.Size.Y);
        }

        /// <summary>Writes a matrix row by row, M11 to M44.</summary>
        public void WriteMatrix4x4(Matrix4x4 value)
        {
            for (int row = 0; row < 4; row++)
            {
                for (int column = 0; column < 4; column++)
                    WriteF32(value[row, column]);
            }
        }
    }
}
