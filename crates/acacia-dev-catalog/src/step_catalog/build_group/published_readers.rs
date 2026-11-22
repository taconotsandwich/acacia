use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use super::{Build, CatalogStep, Place, claimable};
use crate::step_catalog::body::cargo_words;

#[derive(Default)]
pub(super) struct Reader {
    pub groups: BTreeSet<String>,
    pub folders: BTreeSet<String>,
}

pub(super) fn readers<'a>(
    root: &Path,
    steps: &'a [CatalogStep],
    builds: &BTreeMap<&str, Build>,
    shared: &BTreeSet<Place>,
) -> BTreeMap<&'a str, Reader> {
    let mut readers = BTreeMap::<&str, Reader>::new();
    for consumer in steps {
        let command = cargo_words(&consumer.command);
        let [
            "cargo",
            "run",
            "-p",
            "acacia-acceptance",
            "--",
            "catalog",
            inputs @ ..,
        ] = command.as_slice()
        else {
            continue;
        };
        let inputs = inputs
            .iter()
            .map(|input| root.join(input))
            .collect::<BTreeSet<_>>();
        for producer in steps {
            let Some(build) = builds.get(producer.id.as_str()) else {
                continue;
            };
            if build.place.package != "acacia-acceptance" {
                continue;
            }
            let publishes_input = producer.lines.iter().any(|line| {
                let words = cargo_words(line);
                matches!(words.as_slice(),
                    ["cargo", "run", "-p", "acacia-acceptance", "--", "partition", _, output]
                    if inputs.contains(&root.join(output)))
            });
            if !publishes_input {
                continue;
            }
            let reader = readers.entry(consumer.id.as_str()).or_default();
            if !shared.contains(&build.place) {
                reader.groups.insert(build.key.clone());
            }
            if let Some(folder) = build.own_dir.as_deref().filter(|folder| claimable(folder)) {
                reader
                    .folders
                    .insert(root.join(folder).display().to_string());
            }
        }
    }
    readers
}
