using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        /// <summary>
        /// The scripts the reload snapshot stores, and the fields of each it stores, by the
        /// rules script discovery and native field storage use, so the value-tree codecs
        /// and the generated script serializer module agree on both.
        /// </summary>
        internal static class TreeScripts
        {
            /// <summary>True when <paramref name="type"/> is a script the generated serializer module owns.</summary>
            internal static bool IsScript(INamedTypeSymbol type) =>
                type.TypeKind == TypeKind.Class
                && !type.IsAbstract
                && GeneratorTypes.InheritsFrom(type, BehaviourName)
                && !IsUnsupportedScriptShape(type);

            /// <summary>
            /// The serialized fields of <paramref name="script"/> that native storage does not
            /// keep across a reload: every field but the fixed and dynamic native ones, the
            /// <c>[Reference]</c> fields and the native aggregates.
            /// </summary>
            internal static List<IFieldSymbol> ReloadFields(INamedTypeSymbol script, Compilation compilation)
            {
                var references = new ReferenceModelBuilder(compilation);
                var native = new HashSet<string>(StringComparer.Ordinal);
                foreach (
                    FixedNativeFieldInfo field in CollectFixedNativeFields(script, compilation, references, woven: true)
                )
                    native.Add(field.Name);
                foreach (
                    SerializableFieldInfo field in CollectDynamicFields(script, compilation, references, woven: true)
                )
                {
                    if (IsNativeBackedDynamicField(field))
                        native.Add(field.Name);
                }
                var stored = new HashSet<string>(StringComparer.Ordinal);
                foreach (SerializableFieldInfo field in CollectSerializableFields(script, compilation, references))
                {
                    if (!field.IsNativeBacked && !native.Contains(field.Name))
                        stored.Add(field.Name);
                }
                return OwnerSerializedFields(script, compilation.Assembly)
                    .Where(field => stored.Contains(field.Name))
                    .ToList();
            }
        }
    }
}
