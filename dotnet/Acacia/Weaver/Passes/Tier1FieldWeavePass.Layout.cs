using Acacia.Shared;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;

namespace Acacia.Weaver.Passes;

public sealed partial class Tier1FieldWeavePass
{
    // ------------------------------------------------------------------
    // Plan
    // ------------------------------------------------------------------

    private static Dictionary<FieldDefinition, WovenField> BuildPlan(
        ModuleDefinition module,
        IReadOnlyList<CanonicalTypeMetadata> manifestTypes
    )
    {
        // In-module type lookup normalizing Cecil's nested-type '/' separator to
        // the '.' the generator's fully-qualified names use.
        var typesByName = new Dictionary<string, TypeDefinition>(System.StringComparer.Ordinal);
        foreach (TypeDefinition type in module.GetTypes())
        {
            typesByName[type.FullName.Replace('/', '.')] = type;
        }

        var plan = new Dictionary<FieldDefinition, WovenField>();
        foreach (CanonicalTypeMetadata manifestType in manifestTypes)
        {
            if (!typesByName.TryGetValue(manifestType.FullName, out TypeDefinition? scriptType))
            {
                throw new WeaverException(
                    $"ECS field manifest names type '{manifestType.FullName}', but no such type is "
                        + $"defined in assembly '{module.Assembly.Name.Name}'. The generated manifest and the "
                        + "compiled assembly are out of step; rebuild."
                );
            }

            for (int i = 0; i < manifestType.Layout.Fields.Count; i++)
            {
                CanonicalFieldLayout entry = manifestType.Layout.Fields[i];
                CanonicalFixedField field = entry.Field;
                if (field.MemberPath.Count != 1)
                {
                    continue;
                }

                (TypeDefinition declaring, FieldDefinition definition)? located = LocateField(
                    scriptType,
                    field.MemberPath[0]
                );
                if (located is null)
                {
                    if (IsWovenByBaseInOtherAssembly(module, scriptType, field.MemberPath[0]))
                    {
                        // That assembly's accessor serves the slot. ValidateInheritedLayouts
                        // has already proved the slot is where the accessor looks.
                        continue;
                    }

                    throw new WeaverException(
                        $"ECS field manifest lists field '{field.Name}' on '{manifestType.FullName}', "
                            + "but no such instance field exists on the type or its base chain. The generated "
                            + "manifest and the compiled assembly are out of step; rebuild."
                    );
                }

                (TypeDefinition declaring, FieldDefinition definition) = located.Value;

                if (declaring.Module != module)
                {
                    throw CrossAssemblyFieldError(manifestType.FullName, field.Name, declaring);
                }

                (FieldWeaveKind kind, TypeReference? refElement) = ClassifyField(field, definition);
                uint fieldId = manifestType.FieldIds[field.Name];

                if (plan.TryGetValue(definition, out WovenField? existing))
                {
                    if (existing.Offset != entry.Offset || existing.FieldId != fieldId)
                    {
                        throw new WeaverException(
                            $"serialized field '{declaring.FullName}.{field.Name}' resolves to inconsistent "
                                + $"blob offsets ({existing.Offset} vs {entry.Offset}) across the concrete script "
                                + "types "
                                + "that inherit it. A single baked property offset cannot satisfy a base field "
                                + "whose subclasses reorder the blob; this inheritance shape is not supported."
                        );
                    }

                    continue;
                }

                plan.Add(
                    definition,
                    new WovenField(
                        declaring,
                        definition,
                        entry.Offset,
                        field.Size,
                        field.TypeTag,
                        kind,
                        refElement,
                        field.HasInitializer
                    )
                    {
                        FieldId = fieldId,
                    }
                );
            }

            // Variable-size dynamic fields carry no repr(C) offset; a woven string
            // is stored by name in native DynamicScriptFields. Only scalar strings
            // are woven at this tier; later native weaving passes handle the
            // remaining dynamic scalar and collection shapes.
            foreach (CanonicalDynamicField dynamicField in manifestType.DynamicFields)
            {
                if (dynamicField.MemberPath.Count != 1)
                {
                    continue;
                }
                if (
                    dynamicField.Kind != ScriptFieldTagContract.DynamicScalarKind
                    || dynamicField.ValueTag != ScriptFieldTagContract.String
                )
                {
                    continue;
                }

                (TypeDefinition declaring, FieldDefinition definition)? locatedString = LocateField(
                    scriptType,
                    dynamicField.MemberPath[0]
                );
                if (locatedString is null)
                {
                    throw new WeaverException(
                        $"ECS field manifest lists dynamic string field '{dynamicField.Name}' on "
                            + $"'{manifestType.FullName}', but no such instance field exists on the type or its "
                            + "base chain. The generated manifest and the compiled assembly are out of step; rebuild."
                    );
                }

                (TypeDefinition declaring, FieldDefinition definition) = locatedString.Value;

                if (definition.FieldType.FullName != StringFullName)
                {
                    throw new WeaverException(
                        $"field '{definition.FullName}' is tagged as a dynamic string (tag "
                            + $"{ScriptFieldTagContract.String}) but its type is "
                            + $"'{definition.FieldType.FullName}', not System.String. The generated manifest "
                            + "and the compiled assembly are out of step; rebuild."
                    );
                }

                if (declaring.Module != module)
                {
                    throw CrossAssemblyFieldError(manifestType.FullName, dynamicField.Name, declaring);
                }

                if (plan.ContainsKey(definition))
                {
                    continue;
                }

                plan.Add(
                    definition,
                    new WovenField(
                        declaring,
                        definition,
                        0,
                        0,
                        ScriptFieldTagContract.String,
                        FieldWeaveKind.StringDynamic,
                        null,
                        dynamicField.HasInitializer
                    )
                    {
                        FieldId = manifestType.FieldIds[dynamicField.Name],
                    }
                );
            }
        }

        return plan;
    }
}
