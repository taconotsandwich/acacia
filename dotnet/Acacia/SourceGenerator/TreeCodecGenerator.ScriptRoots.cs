using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class TreeCodecGenerator
    {
        internal sealed partial class ModelBuilder
        {
            /// <summary>
            /// One root per script of the compilation, over the fields the reload snapshot
            /// stores. A script is never stored by value, so its codec only reads into the
            /// live instance; its fields decide the codec, not <c>[Serializable]</c>.
            /// </summary>
            public void AddScriptRoots()
            {
                foreach (
                    INamedTypeSymbol type in BehaviourRegistrationGenerator.TreeReferenceModel.CompilationTypes(
                        _compilation
                    )
                )
                {
                    if (
                        type.IsFileLocal
                        || !BehaviourRegistrationGenerator.TreeScripts.IsScript(type)
                        || _objects.ContainsKey(type)
                    )
                        continue;
                    var model = new ObjectModel(
                        type,
                        type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat),
                        type.CanonicalName(),
                        isClass: true,
                        owned: true,
                        dataAsset: false
                    );
                    _objects.Add(type, model);
                    var fields = BehaviourRegistrationGenerator.TreeScripts.ReloadFields(type, _compilation);
                    fields.Sort(
                        (left, right) => CompareUtf8(FieldModel.KeyOf(left.Name), FieldModel.KeyOf(right.Name))
                    );
                    foreach (IFieldSymbol field in fields)
                    {
                        bool needsAccessor = !_compilation.IsSymbolAccessibleWithin(field, _compilation.Assembly);
                        if (needsAccessor && IsNestedInGeneric(field.ContainingType))
                        {
                            model.Problem = new Problem(
                                field.Type.ToDisplayString(),
                                "a non-public field of a type nested in a generic type cannot be reached",
                                field
                            );
                            break;
                        }
                        string? ownerCast =
                            !needsAccessor && GeneratorFields.FindHidingField(type, field) != null
                                ? field.ContainingType.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)
                                : null;
                        model.Fields.Add(new FieldModel(field, ReloadShape(field.Type), ownerCast, needsAccessor));
                    }
                }
            }

            /// <summary>
            /// A bare asset is stored by its id and read back as the loaded asset, or null when
            /// none is loaded; any other field type by its value-tree shape.
            /// </summary>
            private Shape ReloadShape(ITypeSymbol type)
            {
                if (
                    type.TypeKind != TypeKind.Class
                    || type is not INamedTypeSymbol asset
                    || !GeneratorTypes.InheritsFrom(asset, "Asset")
                    || !IsAccessible(type)
                )
                {
                    return ValueShape(type);
                }
                string code = type.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat);
                return Shape.Leaf(
                    code,
                    "global::Acacia.Engine.CompilerServices.ScriptSerializer.LoadedAsset<" + code + ">({0})",
                    TreeWriterType + ".Of(global::Acacia.Engine.AssetRef<" + code + ">.From({0}?.Id ?? default))"
                );
            }
        }
    }
}
