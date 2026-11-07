//! What a step does to bins: the slots its commands build, remove or clear,
//! and those it runs, read from each line it runs, the recipes, scripts and
//! projects those start, and the code its tests and bins reach.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::just;
use super::msbuild;
use super::program::{Compiler, Features};
use super::reach::Analysis;
use super::shell::{self, Command};
use super::sites::{Site, SiteFolder};
use crate::cargo_inventory::CargoInventory;
use crate::step_catalog::dump::Dump;
use crate::step_catalog::{CatalogStep, EnvValue};

/// A command's environment: `Some` for a variable set, `None` for one
/// removed.
pub(super) type Env = BTreeMap<String, Option<String>>;

/// How deep commands may start commands: deeper is a cycle.
const DEPTH: usize = 12;

/// Where Cargo leaves a bin: the folder, relative to the root, or any folder
/// under it.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Slot {
    pub(super) folder: String,
    pub(super) bin: String,
    pub(super) under: bool,
}

fn within(folder: &str, parent: &str) -> bool {
    folder == parent
        || folder
            .strip_prefix(parent)
            .is_some_and(|rest| rest.starts_with('/'))
}

impl Slot {
    /// A concrete file under the workspace target folder.
    pub(super) fn target(word: &str) -> Option<Self> {
        let path = word.strip_prefix("./").unwrap_or(word);
        if !path.starts_with("target/") {
            return None;
        }
        let (folder, file) = path.rsplit_once('/')?;
        Some(Self {
            folder: folder.to_owned(),
            bin: file.strip_suffix(".exe").unwrap_or(file).to_owned(),
            under: false,
        })
    }

    /// Whether the two can be the same file.
    pub(super) fn meets(&self, other: &Slot) -> bool {
        self.bin == other.bin
            && (self.folder == other.folder
                || (self.under && within(&other.folder, &self.folder))
                || (other.under && within(&self.folder, &other.folder)))
    }

    /// Whether removing `folder` with everything in it can remove it.
    pub(super) fn cleared_by(&self, folder: &str) -> bool {
        within(&self.folder, folder) || (self.under && within(folder, &self.folder))
    }

    fn place(&self) -> Place {
        Place {
            folder: self.folder.clone(),
            under: self.under,
        }
    }
}

impl std::fmt::Display for Slot {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let under = if self.under { "/**" } else { "" };
        write!(formatter, "{}{under}/{}", self.folder, self.bin)
    }
}

/// The folder a running executable sits in.
#[derive(Clone, Debug)]
pub(super) struct Place {
    pub(super) folder: String,
    pub(super) under: bool,
}

impl Place {
    pub(super) fn slot(&self, bin: &str) -> Slot {
        Slot {
            folder: self.folder.clone(),
            bin: bin.to_owned(),
            under: self.under,
        }
    }
}

/// How a write makes a bin.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Build {
    /// A Cargo command the guard reads: each package it selects with the
    /// features it enables, whether it unifies development dependencies'
    /// features as tests do, and what in its environment changes the build.
    Cargo {
        packages: Vec<(String, BTreeSet<String>)>,
        test: bool,
        env: Vec<String>,
    },
    /// A write the guard cannot read, which never matches another.
    Opaque(String),
}

/// How a step starts a bin. `cargo run` execs it as soon as Cargo leaves
/// it; anything else execs whatever is there when it starts.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Via {
    Run,
    Exec,
}

#[derive(Debug, Default)]
pub(super) struct Effects {
    pub(super) writes: BTreeSet<(Slot, Build)>,
    pub(super) removes: BTreeSet<Slot>,
    /// Folders removed with everything in them.
    pub(super) clears: BTreeSet<String>,
    pub(super) uses: BTreeMap<Slot, Via>,
    pub(super) errors: Vec<String>,
    /// The bins already followed, with their arguments.
    followed: BTreeSet<(Slot, Vec<String>, Option<Features>)>,
}

impl Effects {
    pub(super) fn uses(&mut self, slot: Slot, via: Via) {
        let entry = self.uses.entry(slot).or_insert(via);
        *entry = (*entry).max(via);
    }
}

/// What the guard reads a step with.
pub(super) struct Reader<'a> {
    pub(super) root: &'a Path,
    pub(super) inventory: &'a CargoInventory,
    pub(super) dump: Option<&'a Dump>,
    pub(super) analysis: &'a Analysis,
}

/// A path under the target folder that names a member bin.
pub(super) fn slot_path(word: &str, analysis: &Analysis) -> Option<Slot> {
    let slot = Slot::target(word)?;
    analysis
        .workspace
        .bins
        .contains_key(&slot.bin)
        .then_some(slot)
}

impl Reader<'_> {
    /// Everything the step's lines, and the probes it runs first, do.
    pub(super) fn step(&self, step: &CatalogStep) -> Effects {
        let mut env = Env::new();
        for (name, value) in &step.env {
            let (EnvValue::Literal(value) | EnvValue::Workspace(value)) = value;
            env.insert(name.clone(), Some(value.clone()));
        }
        for name in &step.unset {
            env.insert(name.clone(), None);
        }
        let mut effects = Effects::default();
        for words in &step.lines {
            self.command(
                &Command {
                    env: env.clone(),
                    words: words.clone(),
                },
                &mut effects,
                0,
            );
        }
        // The step runner runs a step's probes in the step's own slot, but
        // with its own environment: a probe runs once a run, and its result
        // serves every step that names it.
        for kind in step.probe.iter().flat_map(|probe| probe.split(',')) {
            self.command(
                &Command {
                    env: Env::new(),
                    words: vec!["just".to_owned(), format!("probe::{kind}")],
                },
                &mut effects,
                0,
            );
        }
        effects
    }

    pub(super) fn command(&self, command: &Command, effects: &mut Effects, depth: usize) {
        if depth > DEPTH {
            effects.errors.push(format!(
                "`{}` starts commands {DEPTH} deep",
                command.words.join(" ")
            ));
            return;
        }
        let mut env = command.env.clone();
        let mut words = command.words.as_slice();
        if words.first().map(String::as_str) == Some("env") {
            words = &words[1..];
            loop {
                match words.first().map(String::as_str) {
                    Some("-u") => {
                        if let Some(name) = words.get(1) {
                            env.insert(name.clone(), None);
                        }
                        words = words.get(2..).unwrap_or_default();
                    }
                    Some(word) if word.contains('=') && !word.starts_with('-') => {
                        if let Some((name, value)) = word.split_once('=') {
                            env.insert(name.to_owned(), Some(value.to_owned()));
                        }
                        words = &words[1..];
                    }
                    _ => break,
                }
            }
        }
        // A bin a variable names, the command may run.
        for value in env.values().flatten() {
            if let Some(slot) = slot_path(value, self.analysis) {
                effects.uses(slot, Via::Exec);
            }
        }
        let Some((program, args)) = words.split_first() else {
            return;
        };
        let nested = |line: Vec<String>, env: &Env, effects: &mut Effects| {
            let command = Command {
                env: env.clone(),
                words: line,
            };
            self.command(&command, effects, depth + 1);
        };
        let read = match program.as_str() {
            "rm" => return self.rm(args, effects),
            "cp" => return self.cp(args, effects),
            "cargo" => {
                self.cargo(args, &env, effects, depth);
                true
            }
            "just" => {
                match self.dump.map(|dump| just::commands(dump, args, &env)) {
                    Some(Ok(commands)) => {
                        for command in commands {
                            nested(command.words, &command.env, effects);
                        }
                    }
                    Some(Err(error)) => effects.errors.push(error),
                    None => effects
                        .errors
                        .push(format!("`just {}`: no justfile", args.join(" "))),
                }
                true
            }
            "dotnet" if matches!(args.first().map(String::as_str), Some("test" | "build")) => {
                match msbuild::project(self.root, &args[1..]) {
                    Ok(project) => {
                        for line in project.commands {
                            nested(line, &env, effects);
                        }
                        // A bin a project names, its tests may start.
                        for value in project.values {
                            if let Some(slot) = slot_path(&value, self.analysis) {
                                effects.uses(slot, Via::Exec);
                            }
                        }
                    }
                    Err(error) => effects.errors.push(error),
                }
                true
            }
            _ => {
                if let Some(slot) = slot_path(program, self.analysis) {
                    effects.uses(slot.clone(), Via::Exec);
                    self.follow(&slot, args, None, &env, effects, depth);
                    true
                } else if let Some(text) = self.script(program) {
                    match shell::commands(&text, args, &env) {
                        Ok(commands) => {
                            for command in commands {
                                nested(command.words, &command.env, effects);
                            }
                        }
                        Err(error) => effects.errors.push(format!("{program}: {error}")),
                    }
                    true
                } else {
                    false
                }
            }
        };
        // A bin a command names, it may run; one the guard cannot read may
        // also build or copy it there.
        for word in args {
            if let Some(slot) = slot_path(word, self.analysis) {
                effects.uses(slot.clone(), Via::Exec);
                if !read {
                    effects
                        .writes
                        .insert((slot, Build::Opaque(format!("`{program}` names it"))));
                }
            }
        }
    }

    /// `cp`: it reads each source, which a build beside it can replace
    /// mid-copy as it can a bin it runs, and writes only its destination, or
    /// with a trailing `/` the source's name in that folder.
    fn cp(&self, args: &[String], effects: &mut Effects) {
        let paths = args
            .iter()
            .filter(|arg| !arg.starts_with('-'))
            .collect::<Vec<_>>();
        let Some((destination, sources)) = paths.split_last() else {
            return;
        };
        for source in sources {
            if let Some(slot) = slot_path(source, self.analysis) {
                effects.uses(slot, Via::Exec);
            }
            let copy = match destination.strip_suffix('/') {
                Some(folder) => format!("{folder}/{}", source.rsplit('/').next().unwrap_or(source)),
                None => (*destination).clone(),
            };
            if let Some(slot) = slot_path(&copy, self.analysis) {
                effects
                    .writes
                    .insert((slot, Build::Opaque("`cp` copies onto it".to_owned())));
            }
        }
    }

    /// `rm`: a file it removes, or with `-r` a folder with all it holds.
    fn rm(&self, args: &[String], effects: &mut Effects) {
        let recursive = args
            .iter()
            .any(|arg| arg.starts_with('-') && arg.contains(['r', 'R']));
        for path in args.iter().filter(|arg| !arg.starts_with('-')) {
            let path = path
                .strip_prefix("./")
                .unwrap_or(path)
                .trim_end_matches('/');
            if recursive {
                effects.clears.insert(path.to_owned());
            } else if let Some(slot) = slot_path(path, self.analysis) {
                effects.removes.insert(slot);
            }
        }
    }

    /// The text of a workspace shell script a command starts.
    fn script(&self, program: &str) -> Option<String> {
        if !program.contains('/') {
            return None;
        }
        let text = std::fs::read_to_string(self.root.join(program)).ok()?;
        let shebang = text.lines().next()?;
        (shebang.starts_with("#!") && shebang.ends_with("sh")).then_some(text)
    }

    /// What the bin in `slot` does when it runs with `words`: the sites its
    /// `main` reaches, from its folder.
    pub(super) fn follow(
        &self,
        slot: &Slot,
        words: &[String],
        features: Option<&Features>,
        env: &Env,
        effects: &mut Effects,
        depth: usize,
    ) {
        let features = features
            .filter(|facts| self.analysis.workspace.bins.get(&slot.bin) == Some(&facts.package));
        if !effects
            .followed
            .insert((slot.clone(), words.to_vec(), features.cloned()))
        {
            return;
        }
        if self.fixture_command(slot, words, env, effects, depth) {
            return;
        }
        let Some(krate) = self.analysis.bin(&slot.bin) else {
            return;
        };
        let compiler = Compiler {
            test: false,
            features: features.cloned(),
        };
        for site in self.analysis.main(krate, words, features) {
            self.site(&site, &slot.place(), &compiler, env, effects, depth + 1);
        }
    }

    /// What a site does, reached by an executable running in `place`: a
    /// test, or a bin.
    pub(super) fn site(
        &self,
        site: &Site,
        place: &Place,
        compiler: &Compiler,
        env: &Env,
        effects: &mut Effects,
        depth: usize,
    ) {
        let run = |slot: Slot, via: Via, features: Option<&Features>, effects: &mut Effects| {
            effects.uses(slot.clone(), via);
            self.follow(&slot, &[], features, env, effects, depth);
        };
        match site {
            Site::BinExe(bin) => {
                if compiler.test {
                    run(
                        place.slot(bin),
                        Via::Exec,
                        compiler.features.as_ref(),
                        effects,
                    );
                }
            }
            Site::Beside { bin, deps } => {
                if !compiler.test || *deps {
                    run(place.slot(bin), Via::Exec, None, effects);
                }
            }
            Site::TargetPath { folder, bin } => {
                let slot = Slot {
                    folder: folder.clone(),
                    bin: bin.clone(),
                    under: false,
                };
                run(slot, Via::Exec, None, effects);
            }
            Site::Cargo(cargo) => {
                let places = match &cargo.folder {
                    SiteFolder::Inherited => {
                        let profile = if cargo.release { "release" } else { "debug" };
                        self.inherited_folder(env, profile)
                            .map(|folder| Place {
                                folder,
                                under: false,
                            })
                            .into_iter()
                            .collect()
                    }
                    SiteFolder::Under(folders) => folders
                        .iter()
                        .map(|folder| Place {
                            folder: folder.clone(),
                            under: true,
                        })
                        .collect(),
                    SiteFolder::Private => Vec::new(),
                };
                for place in places {
                    for bin in &cargo.bins {
                        let slot = place.slot(bin);
                        effects
                            .writes
                            .insert((slot.clone(), Build::Opaque(cargo.label.clone())));
                        if cargo.run {
                            run(slot, Via::Run, None, effects);
                        }
                    }
                }
            }
        }
    }
}
