namespace Acacia.Engine;

/// <summary>The base of a project's own field attributes.</summary>
/// <remarks>
/// Every subclass on a serialized field reaches the field's descriptor as one
/// attribute, named by the subclass's descriptor key
/// (<c>script://GameAssembly/</c> and its full name) and carrying its
/// constructor arguments by parameter name and its named arguments by member
/// name. The inspector keeps the field's default row for it, unless the
/// editor has a <c>FieldDrawer</c> declared for the subclass with
/// <c>[CustomFieldDrawer(typeof(...))]</c>: then the drawer's GUI shows in
/// place of the row.
/// </remarks>
[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
public abstract class InspectorAttribute : Attribute { }
