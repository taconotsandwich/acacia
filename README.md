# Acacia

Acacia is a game engine and editor written in Rust, with game scripts in C# or Rust.

Acacia is a personal project that I build for my own use. I publish it to share my ideas on
engine design. You are welcome to laugh at them or share ideas with me through the following
social media:

- Website: [taconotsandwich.com](https://taconotsandwich.com/)
- Twitter: [@sandwichnottaco](https://twitter.com/sandwichnottaco)
- Threads: [@taconotsandwich](https://www.threads.com/@taconotsandwich)

## Agents and humans working together

The repository is set up so a coding agent and a human can work in it side by side, with the
same rules and the same tools:

- `AGENTS.md` states the working rules. The skills in `.agents/skills/` hold the detail for each
  task: making a change, naming public API, running checks, landing branches.
- `ARCHITECTURE.md` at the root and in every crate maps the code, and stays true with every
  commit, so either reader can find their way without reading everything.
- The `just` recipes are the single entry points for building and checking. Each one runs at
  the narrow `core` engine profile unless packages are named, so a run stays scoped to the
  change.
- Each line of work gets its own worktree under `worktree/` and its own branch, so several
  agents and a human can work in parallel.
- `CONTRIBUTING.md` fixes the branch and commit format. A commit an agent helped write names it
  in an `Assisted-by` trailer, and every commit carries a human's `Signed-off-by`.

## Status

Acacia is not recommended for production use.

Acacia is freezing its API. The public Rust, C# and C ABI surfaces are being settled first;
optimization of the engine code and of the toolset comes after the freeze. Until then, expect
public names and saved formats to change between commits.

## Platforms

| | Linux | macOS | Windows | Android | iOS | Web |
|---|---|---|---|---|---|---|
| Games (the player) | yes | yes | yes | yes | yes | yes |
| Dedicated server | yes | | | | | |
| Editor, launcher and build toolset | yes | yes | not planned yet | | | |

Games ship on `acacia-runtime`: as a desktop executable, an Android or Web library, an iOS
static library or a dedicated server. `acacia-boot` hosts games on no-std targets. Rendering
runs on Metal on macOS, on Vulkan on Linux and Windows, and on wgpu.

The editor and the build toolset run on Linux and macOS. Windows is a target for games only;
running the editor or the toolset on Windows is not planned yet.

## What is here

- `crates/`: every Rust crate.
  - The engine is split into packages, declared in
    `crates/acacia-engine-packages/catalog/packages.toml`. A project turns on the packages it
    uses in its `acacia.toml`.
  - Games link the `acacia` facade crate.
  - The `acacia` command-line tool, the launcher and the editor are built from here too.
- `dotnet/Acacia/`: the C# assemblies that scripts and editor extensions compile against.
- `shaders/`: the shared WGSL, including the `@acacia/` modules project shaders import.
- `samples/`: project templates for `acacia new --template`.
- `docs/`: the API site, generated from the code with `just docs`.

`ARCHITECTURE.md` maps the code across crates, and each crate has its own
`ARCHITECTURE.md`.

## Getting started

Requirements:

- Rust through rustup. `rust-toolchain.toml` pins the version and the targets.
- [just](https://github.com/casey/just).
- [sccache](https://github.com/mozilla/sccache): `.cargo/config.toml` runs every rustc through
  it.
- [cargo-nextest](https://nexte.st/), for most of the checks.

`just vendor` fetches the rest into `local/`: the .NET SDK, Node, jq, mold, FFmpeg and the other
pinned tools.

Optional, each needed only by the recipe it serves:

| Tool | Used by |
|---|---|
| cargo-deny, cargo-machete | `just deps`: supply-chain policy and unused dependencies |
| cargo-hack | the feature-coverage rows of `just check` |
| cargo-llvm-cov | `just coverage` |
| cargo-mutants, kani-verifier, the Miri nightly | `just prove` |
| mdbook | `just docs` |
| Podman or Docker | the checks that run in containers: the Fedora development image (`containers/fedora/run`), the Android emulator, a KDE desktop session and the dedicated server images |

`.config/dev-tools.toml` pins the version of every tool.

Then, from the repository root:

```sh
just vendor          # fetch the pinned C++ sources into vendor/ and the pinned tools (.NET SDK, ...) into local/
just bundle          # build a development bundle of the tools
just check           # run the fast checks
just docs serve      # build and serve the API site locally
```

Every recipe builds the `core` engine profile unless `--engine-profile` names packages. Run
`just --list` for all recipes.

## Scripting

- **C#:** scripts compile against `Acacia.Engine`. The engine hosts CoreCLR, with hot reload in
  the editor.
- **Rust:** scripts are written against the `acacia` facade crate.

## Contributing

Acacia takes no pull requests or issues until its API reaches its first version.

`CONTRIBUTING.md` covers branches, commits and sign-off. `AGENTS.md` covers the working rules
for agents and humans alike.

## License

The engine runtime, the extension SDK and the C# assemblies are under the MIT License. The
editor, the launcher, the command-line tool and the build tools are under MPL-2.0. The sample
projects are under MIT-0. See `LICENSE.md` for exactly which parts each license covers.
