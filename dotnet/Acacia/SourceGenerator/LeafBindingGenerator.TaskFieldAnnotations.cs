// Reads what a configuration field declares beyond its type: where the editor's choices for its
// value come from, and what the value claims while the task runs. Both go to the manifest as data
// for the editor, beside the field they describe, and neither reaches the runtime.

#nullable enable

using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    public partial class LeafBindingGenerator
    {
        private const string TaskChoicesAttributeName = "Acacia.Engine.Behavior.BehaviorTaskChoicesAttribute";
        private const string TaskClaimAttributeName = "Acacia.Engine.Behavior.BehaviorTaskClaimAttribute";

        private static void ReadFieldAnnotations(IMethodSymbol constructor, INamedTypeSymbol config, TaskTypeInfo info)
        {
            foreach (IParameterSymbol parameter in constructor.Parameters)
            {
                TaskFieldInfo? field = info.Fields.FirstOrDefault(field => field.Name == parameter.Name);
                if (field == null)
                    continue;

                void Refuse(string reason) =>
                    info.Diagnostics.Add(
                        Diagnostic.Create(
                            InvalidTaskConfigRule,
                            SourceLocation(parameter, info.Location),
                            $"Field '{parameter.Name}' of '{config.Name}' {reason}."
                        )
                    );

                foreach (AttributeData attribute in parameter.GetAttributes())
                {
                    string? annotation = attribute.AttributeClass?.ToDisplayString() switch
                    {
                        TaskChoicesAttributeName => ChoicesJson(attribute, constructor, Refuse),
                        TaskClaimAttributeName => ClaimJson(attribute, parameter, constructor, Refuse),
                        _ => null,
                    };
                    if (annotation != null)
                        field.ManifestAnnotations.Add(annotation);
                }
            }
        }

        private static string? ChoicesJson(AttributeData attribute, IMethodSymbol constructor, Action<string> refuse)
        {
            if (
                attribute.ConstructorArguments.Length != 3
                || attribute.ConstructorArguments[0].Value is not string domain
                || attribute.ConstructorArguments[1].Value is not string source
            )
            {
                return null;
            }

            string[] from = StringValues(attribute.ConstructorArguments[2]);
            if (from.Length == 0)
                refuse("reads its choices from no field");
            foreach (string name in from)
            {
                if (Sibling(constructor, name)?.Type is not INamedTypeSymbol type || !IsAssetRef(type))
                    refuse($"reads its choices from '{name}', which is no AssetRef field of its configuration");
            }

            string? filter = NamedString(attribute, "Filter");
            string? filterFrom = NamedString(attribute, "FilterFrom");
            if (filter != null && filterFrom != null)
                refuse("sets both Filter and FilterFrom");
            if (filterFrom != null && Sibling(constructor, filterFrom) == null)
                refuse($"filters its choices by '{filterFrom}', which is no field of its configuration");

            List<string> members = new List<string>
            {
                "\"domain\":" + GeneratorStrings.JsonString(domain),
                "\"source\":" + GeneratorStrings.JsonString(source),
                "\"from\":" + JsonStrings(from),
            };
            if (filter != null)
                members.Add("\"filter\":" + GeneratorStrings.JsonString(filter));
            if (filterFrom != null)
                members.Add("\"filterFrom\":" + GeneratorStrings.JsonString(filterFrom));
            return "\"choices\":{" + string.Join(",", members) + "}";
        }

        private static string? ClaimJson(
            AttributeData attribute,
            IParameterSymbol parameter,
            IMethodSymbol constructor,
            Action<string> refuse
        )
        {
            if (
                attribute.ConstructorArguments.Length != 1
                || attribute.ConstructorArguments[0].Value is not string group
            )
            {
                return null;
            }

            string[] with = attribute
                .NamedArguments.Where(static argument => argument.Key == "With")
                .SelectMany(static argument => StringValues(argument.Value))
                .ToArray();
            foreach (string name in with)
            {
                if (Sibling(constructor, name) == null)
                    refuse($"claims with '{name}', which is no field of its configuration");
            }

            string? heldWhile = NamedString(attribute, "HeldWhile");
            string? heldValue = NamedString(attribute, "HeldValue");
            if ((heldWhile == null) != (heldValue == null))
                refuse("sets only one of HeldWhile and HeldValue");
            if (heldWhile != null && heldValue != null)
            {
                bool names =
                    Sibling(constructor, heldWhile)?.Type is INamedTypeSymbol { TypeKind: TypeKind.Enum } type
                    && type.GetMembers(heldValue).OfType<IFieldSymbol>().Any(static member => member.IsConst);
                if (!names)
                    refuse(
                        $"holds its claim while '{heldWhile}' is '{heldValue}', which no enum field of its "
                            + "configuration can be"
                    );
            }

            bool zeroIsFree = attribute.NamedArguments.Any(static argument =>
                argument.Key == "ZeroIsFree" && argument.Value.Value is true
            );
            if (zeroIsFree && !(parameter.Type is INamedTypeSymbol named && IsIdentifierType(named)))
                refuse("sets ZeroIsFree but is no identifier");

            List<string> members = new List<string> { "\"group\":" + GeneratorStrings.JsonString(group) };
            if (with.Length > 0)
                members.Add("\"with\":" + JsonStrings(with));
            if (heldWhile != null && heldValue != null)
            {
                members.Add("\"heldWhile\":" + GeneratorStrings.JsonString(heldWhile));
                members.Add("\"heldValue\":" + GeneratorStrings.JsonString(heldValue));
            }
            if (zeroIsFree)
                members.Add("\"zeroIsFree\":true");
            return "\"claim\":{" + string.Join(",", members) + "}";
        }

        private static IParameterSymbol? Sibling(IMethodSymbol constructor, string name) =>
            constructor.Parameters.FirstOrDefault(parameter => parameter.Name == name);

        private static string? NamedString(AttributeData attribute, string name) =>
            attribute
                .NamedArguments.Where(argument => argument.Key == name)
                .Select(static argument => argument.Value.Value as string)
                .FirstOrDefault();

        private static string[] StringValues(TypedConstant constant) =>
            constant.Kind == TypedConstantKind.Array
                ? constant.Values.Select(static value => value.Value).OfType<string>().ToArray()
                : Array.Empty<string>();

        private static string JsonStrings(IEnumerable<string> values) =>
            "[" + string.Join(",", values.Select(GeneratorStrings.JsonString)) + "]";
    }
}
