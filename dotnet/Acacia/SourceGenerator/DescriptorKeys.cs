using System;
using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    /// <summary>Descriptor keys and the stable ids derived from them.</summary>
    internal static class DescriptorKeys
    {
        /// <summary>
        /// UUIDv5 for a descriptor key, matching Rust
        /// <c>acacia_api_desc::DescriptorKey::descriptor_id</c>:
        /// <c>Uuid::new_v5(NAMESPACE_URL, "acacia://descriptor/{key}")</c>. SHA1 over the
        /// 16-byte big-endian URL-namespace UUID followed by the UTF-8 name; the first 16
        /// bytes become the id with the v5 version and RFC 4122 variant bits stamped in.
        /// </summary>
        internal static string DescriptorId(string key)
        {
            // RFC 4122 URL namespace UUID 6ba7b811-9dad-11d1-80b4-00c04fd430c8,
            // serialized big-endian (network byte order).
            byte[] namespaceBytes = new byte[]
            {
                0x6b, 0xa7, 0xb8, 0x11, 0x9d, 0xad, 0x11, 0xd1,
                0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8
            };
            byte[] nameBytes = Encoding.UTF8.GetBytes("acacia://descriptor/" + key);
            byte[] input = new byte[namespaceBytes.Length + nameBytes.Length];
            Buffer.BlockCopy(namespaceBytes, 0, input, 0, namespaceBytes.Length);
            Buffer.BlockCopy(nameBytes, 0, input, namespaceBytes.Length, nameBytes.Length);

            byte[] hash;
            using (SHA1 sha1 = SHA1.Create())
            {
                hash = sha1.ComputeHash(input);
            }

            hash[6] = (byte)((hash[6] & 0x0F) | 0x50); // version 5
            hash[8] = (byte)((hash[8] & 0x3F) | 0x80); // RFC 4122 variant

            StringBuilder sb = new StringBuilder(36);
            for (int i = 0; i < 16; i++)
            {
                if (i == 4 || i == 6 || i == 8 || i == 10)
                    sb.Append('-');
                sb.Append(hash[i].ToString("x2", CultureInfo.InvariantCulture));
            }
            return sb.ToString();
        }

        /// <summary>
        /// The catalog key of an asset type: its <c>[AssetCatalogType(key)]</c> argument,
        /// or the type's simple name.
        /// </summary>
        internal static string AssetKey(INamedTypeSymbol assetType)
        {
            foreach (AttributeData attr in assetType.GetAttributes())
            {
                if (!GeneratorTypes.IsExactEngineType(attr.AttributeClass, "AssetCatalogTypeAttribute"))
                {
                    continue;
                }
                if (attr.ConstructorArguments.Length == 1 &&
                    attr.ConstructorArguments[0].Value is string key)
                {
                    return key;
                }
            }

            return assetType.Name;
        }
    }
}
