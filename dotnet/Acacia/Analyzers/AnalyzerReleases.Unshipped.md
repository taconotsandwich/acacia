### New Rules

Rule ID | Category | Severity | Notes
--------|----------|----------|-------
ACAAPI001 | Acacia.Api | Disabled | Asset handle class must end in Asset after any dimension suffix
ACAAPI002 | Acacia.Api | Disabled | Type or member name must follow acronym and dimension spelling
ACAAPI003 | Acacia.Api | Disabled | Namespace must match the folder path under dotnet/
ACAAPI004 | Acacia.Api | Disabled | Authored file must hold one top-level type matching the file name
ACAAPI005 | Acacia.Api | Disabled | Nested types must be non-public
ACAAPI006 | Acacia.Api | Disabled | Do not use Obsolete attribute
ACAAPI007 | Acacia.Api | Disabled | Public C# API has no Rust script-API twin
ACAAPI008 | Acacia.Api | Disabled | Public Rust script-API item has no C# twin
ACAAPI009 | Acacia.Api | Disabled | Matched Rust script-seed twin emitted only when AcaciaEmitTwinSeed=true
ACAAPI010 | Acacia.Api | Disabled | Rust and C# name the same item differently
ACAAPI011 | Acacia.Api | Disabled | NoRustTwin and NoCSharpTwin need a non-empty reason
ACAAPI012 | Acacia.Api | Disabled | NoCSharpTwin names no Rust item of this assembly
ACAAPI013 | Acacia.Api | Disabled | NoCSharpTwin names an item that has a C# twin
ACAAPI014 | Acacia.Api | Disabled | NoCSharpTwin lists a path twice
