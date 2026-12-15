using System;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    internal sealed class InterfaceViolationEntry : IEquatable<InterfaceViolationEntry>
    {
        public string InterfaceName { get; }
        public string RequiredBase { get; }

        public InterfaceViolationEntry(string interfaceName, string requiredBase)
        {
            InterfaceName = interfaceName;
            RequiredBase = requiredBase;
        }

        public bool Equals(InterfaceViolationEntry? other)
        {
            if (other is null)
                return false;
            return InterfaceName == other.InterfaceName && RequiredBase == other.RequiredBase;
        }

        public override bool Equals(object? obj) => Equals(obj as InterfaceViolationEntry);

        public override int GetHashCode() => InterfaceName.GetHashCode() ^ RequiredBase.GetHashCode();
    }
}
