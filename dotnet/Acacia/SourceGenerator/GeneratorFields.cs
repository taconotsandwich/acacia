using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Reflection.Metadata;
using System.Reflection.Metadata.Ecma335;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    /// <summary>
    /// The one rule for which fields the generators serialize. A declared field is serialized
    /// when it is an instance field that is not const, static or readonly, is public or carries
    /// <c>[SerializeField]</c>, and does not carry <c>[NonSerialized]</c>. A field declared in
    /// another assembly counts only when public: a build does not import another assembly's
    /// non-public members, so seeing them through an IDE project reference must not change the
    /// output. Over a hierarchy the rule applies to each declared field first; then, walking
    /// derived to base, the most-derived serialized field of each name wins.
    /// </summary>
    internal static class GeneratorFields
    {
        /// <summary>
        /// True when <paramref name="field"/> is serialized for code generated into <paramref name="consumer"/>.
        /// </summary>
        internal static bool IsSerialized(IFieldSymbol field, IAssemblySymbol consumer)
        {
            if (field.IsStatic || field.IsConst || field.IsReadOnly || HasNonSerialized(field))
                return false;
            if (field.DeclaredAccessibility == Accessibility.Public)
                return true;
            return SymbolEqualityComparer.Default.Equals(field.ContainingAssembly, consumer)
                && HasSerializeField(field);
        }

        /// <summary>
        /// The serialized fields of <paramref name="type"/> and its bases, stopping before the
        /// first type <paramref name="stopAt"/> accepts: one field per name, the most-derived
        /// serialized one. Fields come in declaration order, grouped by declaring type from
        /// derived to base, or from base to derived when <paramref name="baseFirst"/> is set.
        /// </summary>
        internal static List<IFieldSymbol> Collect(
            INamedTypeSymbol type,
            IAssemblySymbol consumer,
            Func<INamedTypeSymbol, bool>? stopAt = null,
            bool baseFirst = false
        )
        {
            var declaringTypes = new List<List<IFieldSymbol>>();
            var names = new HashSet<string>(StringComparer.Ordinal);
            for (
                INamedTypeSymbol? current = type;
                current != null && (stopAt == null || !stopAt(current));
                current = current.BaseType
            )
            {
                var declared = new List<IFieldSymbol>();
                foreach (ISymbol member in current.GetMembers())
                {
                    if (member is IFieldSymbol field && IsSerialized(field, consumer) && names.Add(field.Name))
                        declared.Add(field);
                }
                declaringTypes.Add(declared);
            }
            if (baseFirst)
                declaringTypes.Reverse();
            return declaringTypes.SelectMany(fields => fields).ToList();
        }

        /// <summary>
        /// The instance field that the name of <paramref name="field"/> binds to on
        /// <paramref name="from"/> when that is not <paramref name="field"/> itself: the nearest
        /// same-named instance field declared between <paramref name="from"/> and the declaring
        /// type of <paramref name="field"/>.
        /// </summary>
        internal static IFieldSymbol? FindHidingField(INamedTypeSymbol from, IFieldSymbol field)
        {
            for (
                INamedTypeSymbol? current = from;
                current != null && !SymbolEqualityComparer.Default.Equals(current, field.ContainingType);
                current = current.BaseType
            )
            {
                foreach (ISymbol member in current.GetMembers(field.Name))
                {
                    if (member is IFieldSymbol { IsStatic: false } hiding)
                        return hiding;
                }
            }
            return null;
        }

        /// <summary>True when <paramref name="symbol"/> carries <c>[Acacia.Engine.SerializeField]</c>.</summary>
        internal static bool HasSerializeField(ISymbol symbol) =>
            GeneratorTypes.HasAttribute(symbol, attribute =>
                GeneratorTypes.IsExactEngineType(attribute, "SerializeFieldAttribute")
            );

        /// <summary>
        /// True when <paramref name="symbol"/> carries <c>[System.NonSerialized]</c>. On a field
        /// from a referenced image the attribute survives only as the <c>NotSerialized</c>
        /// metadata flag, which <see cref="ISymbol.GetAttributes"/> does not return, so the
        /// field's metadata row decides.
        /// </summary>
        internal static bool HasNonSerialized(ISymbol symbol) =>
            GeneratorTypes.HasAttribute(symbol, attribute =>
                GeneratorTypes.IsExactSystemType(attribute, "NonSerializedAttribute")
            ) || (symbol is IFieldSymbol field && IsNotSerializedInMetadata(field.OriginalDefinition));

        private static bool IsNotSerializedInMetadata(IFieldSymbol field)
        {
            ModuleMetadata? metadata = field.ContainingModule?.GetMetadata();
            if (metadata == null || field.MetadataToken == 0)
                return false;
            FieldDefinition definition = metadata
                .GetMetadataReader()
                .GetFieldDefinition(MetadataTokens.FieldDefinitionHandle(field.MetadataToken));
            return (definition.Attributes & FieldAttributes.NotSerialized) != 0;
        }
    }
}
