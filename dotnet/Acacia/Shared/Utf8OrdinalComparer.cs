using System.Text;
#if !NET6_0_OR_GREATER
using System;
using System.Collections.Generic;
#endif

namespace Acacia.Shared
{
    internal sealed class Utf8OrdinalComparer : IComparer<string>
    {
        internal static Utf8OrdinalComparer Instance { get; } = new Utf8OrdinalComparer();

        public int Compare(string? left, string? right)
        {
            if (ReferenceEquals(left, right))
                return 0;
            if (left is null)
                return -1;
            if (right is null)
                return 1;

            byte[] leftBytes = Encoding.UTF8.GetBytes(left);
            byte[] rightBytes = Encoding.UTF8.GetBytes(right);
#if NETSTANDARD2_0
            int min = Math.Min(leftBytes.Length, rightBytes.Length);
            for (int index = 0; index < min; index++)
            {
                int cmp = leftBytes[index].CompareTo(rightBytes[index]);
                if (cmp != 0)
                    return cmp;
            }

            return leftBytes.Length.CompareTo(rightBytes.Length);
#else
            return leftBytes.AsSpan().SequenceCompareTo(rightBytes);
#endif
        }
    }
}
