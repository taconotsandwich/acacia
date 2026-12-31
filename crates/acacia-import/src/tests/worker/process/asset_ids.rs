//! How often the driver writes the asset ids by key to its worker.

use std::collections::BTreeMap;

use acacia_asset::{ImportAnalysis, ImportAnalyzeRequest, ImporterResponse};
use acacia_core::AssetId;
use acacia_import_protocol::{ImporterCompletion, ImporterInvocationOutcome};

use super::*;

type AssetIds = Arc<BTreeMap<AssetKey, AssetId>>;

fn source_key(index: usize) -> AssetKey {
    AssetKey::project(format!("assets/source_{index}.txt")).unwrap()
}

/// The ids of `sources` text files.
fn asset_ids(sources: usize) -> AssetIds {
    let ids: BTreeMap<_, _> = (0..sources)
        .map(|index| (source_key(index), source_key(index).deterministic_id()))
        .collect();
    ids.into()
}

/// The bytes one worker is sent when each pass in turn analyzes all its sources.
fn sent_to_one_worker(passes: &[&AssetIds]) -> Vec<u8> {
    let requests: Vec<_> = passes
        .iter()
        .flat_map(|ids| {
            ids.iter().map(|(key, id)| {
                ImporterRequest::Analyze(
                    ImportAnalyzeRequest::new(
                        *id,
                        key.clone(),
                        format!("/project/{}", key.path_without_scheme()),
                        "/project/assets",
                        ImporterSettings::empty(),
                        ImportTarget::default(),
                        Arc::clone(ids),
                    )
                    .unwrap(),
                )
            })
        })
        .collect();
    let mut worker_output = Vec::new();
    for request_id in 1..=requests.len() as u64 {
        let analyzed = ImporterResponse::Analyzed(ImportAnalysis::new("v1").unwrap());
        let completion = ImporterCompletion {
            request_id,
            outcome: ImporterInvocationOutcome::Completed(analyzed),
        };
        write_worker_frame(&mut worker_output, &WorkerFrame::Completed(completion)).unwrap();
    }
    let mut sent = Vec::new();
    let stdin = Mutex::new(CoordinatorFrameWriter::new(&mut sent));
    let mut stdout = worker_output.as_slice();
    let mut next_request_id = 1;
    let (events_tx, _events_rx) = mpsc::sync_channel::<InvocationEvent>(requests.len());
    for request in &requests {
        let response = invoke_protocol(
            &stdin,
            &mut stdout,
            &mut next_request_id,
            "copy",
            request,
            &ImportTarget::default(),
            &events_tx,
        );
        assert!(matches!(response, Ok(ImporterResponse::Analyzed(_))));
    }
    drop(stdin);
    sent
}

/// How often `sent` maps the key of the source `index` to its id. A request
/// names its own source as a value, which does not count.
fn times_mapped(sent: &[u8], index: usize) -> usize {
    let entry = format!("\"{}\":", source_key(index));
    String::from_utf8_lossy(sent).matches(&entry).count()
}

#[test]
fn a_pass_sends_the_asset_ids_once_for_any_number_of_sources() {
    let sent = [2, 9].map(|sources| times_mapped(&sent_to_one_worker(&[&asset_ids(sources)]), 0));

    assert_eq!(sent, [1, 1]);
}

#[test]
fn a_changed_registry_sends_its_asset_ids_and_an_unchanged_one_does_not() {
    let changed = sent_to_one_worker(&[&asset_ids(2), &asset_ids(3)]);
    assert_eq!([0, 2].map(|index| times_mapped(&changed, index)), [2, 1]);

    let unchanged = sent_to_one_worker(&[&asset_ids(2), &asset_ids(2)]);
    assert_eq!(times_mapped(&unchanged, 0), 1);
}

#[test]
fn every_worker_of_a_pass_is_sent_the_asset_ids() {
    let ids = asset_ids(2);
    let sent = [sent_to_one_worker(&[&ids]), sent_to_one_worker(&[&ids])];

    assert_eq!(sent.map(|sent| times_mapped(&sent, 0)), [1, 1]);
}
