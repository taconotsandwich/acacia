using System;
using System.Collections.Generic;
using System.Globalization;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Operations;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        /// <summary>
        /// The value of each static member of the engine mask types, keyed by the type's full
        /// name and the member's name. A mask's members are properties, not constants, so the
        /// generator cannot read them from a referenced assembly; the engine tests pin this
        /// table to the members the engine declares.
        /// </summary>
        private static readonly Dictionary<string, uint> U32MaskMemberValues = new Dictionary<string, uint>(
            StringComparer.Ordinal
        )
        {
            { "Acacia.Engine.Rendering.RenderLayerMask.None", 0u },
            { "Acacia.Engine.Rendering.RenderLayerMask.All", uint.MaxValue },
            { "Acacia.Engine.Rendering.RenderLayerMask.Default", 1u },
            { "Acacia.Engine.Physics.PhysicsLayerMask.None", 0u },
            { "Acacia.Engine.Physics.PhysicsLayerMask.All", uint.MaxValue },
            { "Acacia.Engine.Physics.PhysicsLayerMask.Default", 1u },
            { "Acacia.Engine.Zones.ZoneLayerMask.None", 0u },
            { "Acacia.Engine.Zones.ZoneLayerMask.All", uint.MaxValue },
            { "Acacia.Engine.Zones.ZoneLayerMask.Default", 1u },
            { "Acacia.Engine.Cameras.CameraChannel.Default", 1u },
            { "Acacia.Engine.Cameras.CameraChannel.Channel01", 1u << 1 },
            { "Acacia.Engine.Cameras.CameraChannel.Channel02", 1u << 2 },
            { "Acacia.Engine.Cameras.CameraChannel.Channel03", 1u << 3 },
            { "Acacia.Engine.Cameras.CameraChannel.Channel04", 1u << 4 },
            { "Acacia.Engine.Cameras.CameraChannel.Channel05", 1u << 5 },
            { "Acacia.Engine.Cameras.CameraChannel.Channel06", 1u << 6 },
            { "Acacia.Engine.Cameras.CameraChannel.Channel07", 1u << 7 },
            { "Acacia.Engine.Cameras.CameraChannel.Channel08", 1u << 8 },
            { "Acacia.Engine.Cameras.CameraChannel.Channel09", 1u << 9 },
            { "Acacia.Engine.Cameras.CameraChannel.Channel10", 1u << 10 },
            { "Acacia.Engine.Cameras.CameraChannel.Channel11", 1u << 11 },
            { "Acacia.Engine.Cameras.CameraChannel.Channel12", 1u << 12 },
            { "Acacia.Engine.Cameras.CameraChannel.Channel13", 1u << 13 },
            { "Acacia.Engine.Cameras.CameraChannel.Channel14", 1u << 14 },
            { "Acacia.Engine.Cameras.CameraChannel.Channel15", 1u << 15 },
        };

        /// <summary>
        /// The JSON of an engine mask initializer: the <c>uint</c> it holds, written as a
        /// <c>uint</c> field's default is.
        /// </summary>
        private static bool TrySerializeMaskValue(IOperation operation, ITypeSymbol targetType, out string json)
        {
            if (IsU32MaskType(targetType) && TryEvaluateMaskBits(operation, out uint value))
            {
                json = value.ToString(CultureInfo.InvariantCulture);
                return true;
            }

            json = string.Empty;
            return false;
        }

        /// <summary>
        /// The <c>uint</c> an expression of mask bits stands for: a constant, <c>default</c>, a
        /// mask constructed from bits, a static member of a mask, or two of these joined by
        /// <c>|</c> or <c>&amp;</c>. The implicit conversions between a mask and its
        /// <c>uint</c> keep the bits, so they are looked through.
        /// </summary>
        private static bool TryEvaluateMaskBits(IOperation operation, out uint value)
        {
            operation = UnwrapDefaultOperation(operation);
            value = 0u;
            if (operation.ConstantValue.HasValue)
                return TryConvertMaskBits(operation.ConstantValue.Value, out value);

            switch (operation)
            {
                case IDefaultValueOperation:
                    return true;
                case IObjectCreationOperation creation
                    when creation.Type != null && IsU32MaskType(creation.Type) && creation.Initializer == null:
                    return creation.Arguments.Length switch
                    {
                        0 => true,
                        1 => TryEvaluateMaskBits(creation.Arguments[0].Value, out value),
                        _ => false,
                    };
                case IPropertyReferenceOperation member
                    when member.Property.IsStatic && IsU32MaskType(member.Property.ContainingType):
                    return U32MaskMemberValues.TryGetValue(
                        member.Property.ContainingType.ClrName() + "." + member.Property.Name,
                        out value
                    );
                case IBinaryOperation binary
                    when binary.OperatorKind is BinaryOperatorKind.Or or BinaryOperatorKind.And
                        && (binary.OperatorMethod == null || IsU32MaskType(binary.OperatorMethod.ContainingType)):
                    if (
                        !TryEvaluateMaskBits(binary.LeftOperand, out uint left)
                        || !TryEvaluateMaskBits(binary.RightOperand, out uint right)
                    )
                    {
                        return false;
                    }
                    value = binary.OperatorKind == BinaryOperatorKind.Or ? left | right : left & right;
                    return true;
                default:
                    return false;
            }
        }

        /// <summary>The constant as mask bits, when a <c>uint</c> holds it.</summary>
        private static bool TryConvertMaskBits(object? constant, out uint value)
        {
            value = 0u;
            if (constant == null || constant is bool or string or char or float or double or decimal)
                return false;
            try
            {
                value = Convert.ToUInt32(constant, CultureInfo.InvariantCulture);
                return true;
            }
            catch (OverflowException)
            {
                return false;
            }
        }
    }
}
