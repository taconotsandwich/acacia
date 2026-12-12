# Licensing

Acacia is licensed in two parts. Each Rust crate states its license in the
`license` field of its `Cargo.toml`, and every file inside a crate's
directory is under that crate's license.

## MIT: the engine runtime and the extension SDK

Licensed under the MIT License, in [LICENSE-MIT](LICENSE-MIT):

- Every crate whose `Cargo.toml` says `license = "MIT"`: the engine runtime
  that a game links and ships, and the SDK crates that editor extensions and
  project tests are written against (`acacia-editor-rs`,
  `acacia-editor-protocol`, `acacia-test`, `acacia-test-derive`).
- The .NET projects under `dotnet/`, except `Acacia.PackageContract`:
  `Acacia.Engine`, `Acacia.Editor`, `Acacia.Testing`, and the code that
  enters a game's build, `Acacia.Sdk`, `Acacia.SourceGenerator` and
  `Acacia.Weaver`.
- `shaders/`, `bindings/`, and every other file in this repository that no
  section below names.

## MPL-2.0: the editor and the toolset

Licensed under the Mozilla Public License, version 2.0, in
[LICENSE-MPL-2.0](LICENSE-MPL-2.0):

- Every crate whose `Cargo.toml` says `license = "MPL-2.0"`: the editor,
  launcher, command-line tool, importers, build and packaging tools and the
  development tools.
- `dotnet/Acacia/PackageContract`.

MPL-2.0 applies file by file. Changes to these files stay under MPL-2.0, while
code in files of your own, such as games, scripts, editor plugins and project
tests, and anything the tools generate into your project or build, may be
licensed as you choose.

## MIT-0: the sample projects

`samples/` is licensed under the MIT No Attribution License, in
[samples/LICENSE](samples/LICENSE), so a project created from a sample
carries no notice.

## Third-party code

Vendored and fetched third-party sources, and the patches applied to them,
keep their upstream licenses.
