using System.Security.Cryptography;
using System.Text;
#if !NET6_0_OR_GREATER
using System;
#endif

namespace Acacia.Shared
{
    /// <summary>
    /// Computes canonical UUIDv5 descriptor identifiers matching Rust
    /// <c>acacia_api_desc::DescriptorKey::descriptor_id</c>.
    /// </summary>
    internal static class DescriptorIdContract
    {
        private static readonly byte[] DescriptorNamespace = new byte[]
        {
            0x6b,
            0xa7,
            0xb8,
            0x11,
            0x9d,
            0xad,
            0x11,
            0xd1,
            0x80,
            0xb4,
            0x00,
            0xc0,
            0x4f,
            0xd4,
            0x30,
            0xc8,
        };

        internal static string DescriptorId(string key)
        {
            if (key == null)
                throw new ArgumentNullException(nameof(key));

            byte[] nameBytes = Encoding.UTF8.GetBytes("acacia://descriptor/" + key);
            byte[] input = new byte[DescriptorNamespace.Length + nameBytes.Length];
            Buffer.BlockCopy(DescriptorNamespace, 0, input, 0, DescriptorNamespace.Length);
            Buffer.BlockCopy(nameBytes, 0, input, DescriptorNamespace.Length, nameBytes.Length);

            byte[] hash;
            using (SHA1 sha1 = SHA1.Create())
            {
                hash = sha1.ComputeHash(input);
            }

            hash[6] = (byte)((hash[6] & 0x0f) | 0x50);
            hash[8] = (byte)((hash[8] & 0x3f) | 0x80);

            const string hex = "0123456789abcdef";
            char[] chars = new char[36];
            int output = 0;
            for (int index = 0; index < 16; index++)
            {
                if (index == 4 || index == 6 || index == 8 || index == 10)
                    chars[output++] = '-';
                byte value = hash[index];
                chars[output++] = hex[value >> 4];
                chars[output++] = hex[value & 0x0f];
            }

            return new string(chars);
        }
    }
}
