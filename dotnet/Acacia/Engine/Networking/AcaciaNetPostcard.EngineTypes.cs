// The wire forms of the engine types messages and RPCs send, each defined
// once here and mirrored by a Rust type (the fixture in
// testdata/serialization/net/engine_references.bin pins both sides):
//
// - EntityRef: Option<NetworkEntityId>. None (0x00) for no entity or a dead
//   one; Some (0x01) then the varint network id of a replicated entity.
// - AssetId, which AssetRef<T> wraps: acacia_core::AssetId, a 16-byte
//   big-endian UUID behind its varint length (0x10). The empty id is the nil UUID.
// - Color: four little-endian f32s, R, G, B then A, as [f32; 4].

using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Networking
{
    public ref partial struct PostcardWriter
    {
        private const int AssetIdBytes = 16;

        /// <summary>Writes an entity as the network id of its replicated identity.</summary>
        public void WriteEntityRef(EntityRef value) => WriteNetworkEntityId(Network.NetworkIdOf(value));

        /// <summary>Writes a network id as <c>Option&lt;NetworkEntityId&gt;</c>: 0 is None.</summary>
        internal void WriteNetworkEntityId(ulong networkId)
        {
            WriteOptionTag(networkId != 0);
            if (networkId != 0)
                WriteU64(networkId);
        }

        /// <summary>Writes an asset id as a 16-byte big-endian UUID.</summary>
        public void WriteAssetId(AssetId value)
        {
            WriteSeqLen(AssetIdBytes);
            EnsureCapacity(AssetIdBytes);
            UuidConvert.ToBigEndian(value.Value, _buffer.AsSpan(_position, AssetIdBytes));
            _position += AssetIdBytes;
        }

        /// <summary>Writes a color as four f32s, R, G, B then A.</summary>
        public void WriteColor(Color value)
        {
            WriteF32(value.R);
            WriteF32(value.G);
            WriteF32(value.B);
            WriteF32(value.A);
        }
    }

    public ref partial struct PostcardReader
    {
        private const int AssetIdBytes = 16;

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

        /// <summary>Reads an asset id from a 16-byte big-endian UUID.</summary>
        public AssetId ReadAssetId()
        {
            int length = ReadSeqLen();
            if (length != AssetIdBytes)
                throw new InvalidOperationException(
                    "PostcardReader: an asset id is " + AssetIdBytes + " bytes, not " + length + ".");
            RequireRemaining(AssetIdBytes);
            Guid uuid = UuidConvert.FromBigEndian(_buffer.Slice(_position, AssetIdBytes));
            _position += AssetIdBytes;
            return new AssetId(uuid);
        }

        /// <summary>Reads a color from four f32s, each of which must be in [0, 1].</summary>
        public Color ReadColor()
        {
            float r = ReadF32();
            float g = ReadF32();
            float b = ReadF32();
            float a = ReadF32();
            return new Color(r, g, b, a);
        }
    }
}
