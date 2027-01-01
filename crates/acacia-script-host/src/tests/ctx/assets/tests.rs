//! What the asset seam answers, and which image it asks.
//!
//! The routing tests here stand in for a plugin's view of the host: the sink
//! seam answers out of a table of its own and records what it was asked, which
//! is exactly what an installed seam looks like from the calling image.

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;
use alloc::vec;
use core::cell::RefCell;
use std::thread_local;

use super::*;

/// The handle the sink treats as carrying no load error.
const MESSAGELESS_HANDLE: u64 = 41;
/// The asset id the sink seam returns for any handle query.
const SINK_ASSET_ID: AssetId =
    acacia_core::engine::asset_id_from_bytes([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]);

/// One call, as the far side saw it. Deliberately not an `AssetOpError` or a
/// `AssetState`: those are the types that cannot cross, which is why the seam
/// names operations at all.
#[derive(Debug, PartialEq)]
enum Asked {
    LoadId(AssetId),
    GetLoaded(AssetId, String),
    ResolveKey(String),
    TypeCompatible(AssetId, String),
    Reload(AssetId, usize),
    ResidentCount(String),
    AddCatalog(usize),
    AssetId(u64),
    State(u64),
    Progress(u64),
    ErrorMessage(u64),
    AddRef(u64),
    Release(u64),
    BinaryBytes(u64),
    Text(u64),
    TypeName(AssetId),
    Path(AssetId),
    RawBytes(AssetId),
    WithLoaded(u64),
    StoreLoaderHandle(u64),
    AdoptLoaderHandle,
    Dependencies(AssetId),
    Dependents(AssetId),
    LoadLabel(String),
    PreloadLabel(String),
    LoadGroup(u32),
    UnloadLabel(String),
    GroupCounts(u64),
    GroupHasFailed(u64),
    GroupErrorCount(u64),
    GroupError(u64, usize),
    DisposeGroup(u64),
}

thread_local! {
    /// What the stand-in "other image" was asked.
    static ASKED: RefCell<Vec<Asked>> = const { RefCell::new(Vec::new()) };
}

fn record(entry: Asked) {
    ASKED.with(|asked| asked.borrow_mut().push(entry));
}

fn drain_asked() -> Vec<Asked> {
    ASKED.with(|asked| asked.borrow_mut().drain(..).collect())
}

/// A seam standing in for the image that owns the handle table: it records
/// every call and answers from constants, touching no table at all.
fn sink_seam() -> AssetSeam {
    AssetSeam {
        spawn_node: |_, _, _| Err(acacia_scripting_core::StatusCode::NotReady),
        with_loaded: |handle, visit| {
            record(Asked::WithLoaded(handle));
            visit(&acacia_loader::Text::new("borrowed payload"));
            Ok(())
        },
        store_loader_handle: |handle, slot| {
            record(Asked::StoreLoaderHandle(handle));
            let slot = slot.downcast_mut::<u64>().ok_or(AssetError::WrongType)?;
            *slot = handle;
            Ok(())
        },
        adopt_loader_handle: |loader| {
            record(Asked::AdoptLoaderHandle);
            loader.downcast_ref::<u64>().copied().ok_or(AssetError::WrongType)
        },
        load_id: |_, id| {
            record(Asked::LoadId(id));
            Ok(9)
        },
        get_loaded: |_, id, expected| {
            record(Asked::GetLoaded(id, expected.to_string()));
            Ok(Some(19))
        },
        resolve_key: |_, key| {
            record(Asked::ResolveKey(key.to_string()));
            Ok(SINK_ASSET_ID)
        },
        type_compatible: |_, id, expected| {
            record(Asked::TypeCompatible(id, expected.to_string()));
            Ok(true)
        },
        reload: |_, id, bytes| {
            record(Asked::Reload(id, bytes.len()));
            Ok(())
        },
        resident_count: |_, type_name| {
            record(Asked::ResidentCount(type_name.to_string()));
            Ok(3)
        },
        add_catalog: |_, data| {
            record(Asked::AddCatalog(data.len()));
            Ok(())
        },
        asset_id: |handle| {
            record(Asked::AssetId(handle));
            Ok(SINK_ASSET_ID)
        },
        state: |handle| {
            record(Asked::State(handle));
            Ok(AssetState::Loading)
        },
        progress: |handle| {
            record(Asked::Progress(handle));
            Ok(0.25)
        },
        error_message: |handle, out| {
            record(Asked::ErrorMessage(handle));
            if handle == MESSAGELESS_HANDLE {
                return Ok(false);
            }
            out.clear();
            out.push_str("the loader refused it");
            Ok(true)
        },
        add_ref: |handle| {
            record(Asked::AddRef(handle));
            Ok(())
        },
        release: |handle| {
            record(Asked::Release(handle));
            Ok(())
        },
        binary_bytes: |handle, out| {
            record(Asked::BinaryBytes(handle));
            out.clear();
            out.extend_from_slice(&[1, 2, 3]);
            Ok(())
        },
        text: |handle, out| {
            record(Asked::Text(handle));
            out.clear();
            out.push_str("payload");
            Ok(())
        },
        type_name: |_, id, out| {
            record(Asked::TypeName(id));
            out.clear();
            out.push_str("acacia.loader.text");
            Ok(())
        },
        path: |_, id, out| {
            record(Asked::Path(id));
            out.clear();
            out.push_str("assets/note.txt");
            Ok(())
        },
        raw_bytes: |_, id, out| {
            record(Asked::RawBytes(id));
            out.clear();
            out.extend_from_slice(b"type = \"Weapon\"");
            Ok(())
        },
        dependencies: |_, id, out| {
            record(Asked::Dependencies(id));
            out.clear();
            out.push(SINK_ASSET_ID);
            Ok(())
        },
        dependents: |_, id, out| {
            record(Asked::Dependents(id));
            out.clear();
            out.extend_from_slice(&[SINK_ASSET_ID, SINK_ASSET_ID]);
            Ok(())
        },
        load_label: |_, label| {
            record(Asked::LoadLabel(label.to_string()));
            Ok(21)
        },
        preload_label: |_, label| {
            record(Asked::PreloadLabel(label.to_string()));
            Ok(22)
        },
        load_group: |_, group| {
            record(Asked::LoadGroup(group));
            Ok(23)
        },
        unload_label: |_, label| {
            record(Asked::UnloadLabel(label.to_string()));
            Ok(4)
        },
        group_counts: |handle| {
            record(Asked::GroupCounts(handle));
            Ok((5, 3, 1))
        },
        group_has_failed: |handle| {
            record(Asked::GroupHasFailed(handle));
            Ok(true)
        },
        group_error_count: |handle| {
            record(Asked::GroupErrorCount(handle));
            Ok(2)
        },
        group_error: |handle, index, out| {
            record(Asked::GroupError(handle, index));
            if index == 1 {
                return Err(AssetError::InvalidHandle);
            }
            out.clear();
            out.push_str("not UTF-8");
            Ok(SINK_ASSET_ID)
        },
        dispose_group: |handle| {
            record(Asked::DisposeGroup(handle));
            Ok(())
        },
    }
}

/// A build with no table of its own and no host seam installed still answers
/// every operation. The failure is a value a script can branch on, and the
/// caller's buffers come back untouched, because a seam that reached nothing
/// has nothing to write.
#[test]
fn an_unavailable_seam_fails_every_entry() {
    let seam = AssetSeam::unavailable();
    let world = World::new();
    let id = AssetId::new();
    let mut text = String::from("caller's own");
    let mut bytes = vec![9_u8, 9, 9];

    assert_eq!(seam.load_id(&world, id), Err(AssetError::Unavailable));
    assert_eq!(
        seam.get_loaded(&world, id, "acacia.loader.text"),
        Err(AssetError::Unavailable)
    );
    assert_eq!(seam.resolve_key(&world, "note"), Err(AssetError::Unavailable));
    assert_eq!(
        seam.type_compatible(&world, id, "acacia.loader.text"),
        Err(AssetError::Unavailable)
    );
    assert_eq!(seam.reload(&world, id, b"next"), Err(AssetError::Unavailable));
    assert_eq!(
        seam.resident_count(&world, "acacia.loader.text"),
        Err(AssetError::Unavailable)
    );
    assert_eq!(seam.add_catalog(&world, &[1, 2]), Err(AssetError::Unavailable));
    assert_eq!(seam.asset_id(1), Err(AssetError::Unavailable));
    assert_eq!(seam.state(1), Err(AssetError::Unavailable));
    assert_eq!(seam.progress(1), Err(AssetError::Unavailable));
    assert_eq!(seam.error_message(1, &mut text), Err(AssetError::Unavailable));
    assert_eq!(seam.add_ref(1), Err(AssetError::Unavailable));
    assert_eq!(seam.release(1), Err(AssetError::Unavailable));
    assert_eq!(seam.binary_bytes(1, &mut bytes), Err(AssetError::Unavailable));
    assert_eq!(seam.text(1, &mut text), Err(AssetError::Unavailable));
    assert_eq!(
        (seam.with_loaded)(1, &mut |_| panic!("unavailable payload")),
        Err(AssetError::Unavailable)
    );
    let mut slot = 5_u64;
    assert_eq!((seam.store_loader_handle)(1, &mut slot), Err(AssetError::Unavailable));
    assert_eq!(slot, 5);
    assert_eq!((seam.adopt_loader_handle)(&7_u64), Err(AssetError::Unavailable));
    assert_eq!(seam.type_name(&world, id, &mut text), Err(AssetError::Unavailable));
    assert_eq!(seam.path(&world, id, &mut text), Err(AssetError::Unavailable));
    assert_eq!(seam.raw_bytes(&world, id, &mut bytes), Err(AssetError::Unavailable));
    let mut ids = vec![id];
    assert_eq!((seam.dependencies)(&world, id, &mut ids), Err(AssetError::Unavailable));
    assert_eq!((seam.dependents)(&world, id, &mut ids), Err(AssetError::Unavailable));
    assert_eq!((seam.load_label)(&world, "intro"), Err(AssetError::Unavailable));
    assert_eq!((seam.preload_label)(&world, "intro"), Err(AssetError::Unavailable));
    assert_eq!((seam.load_group)(&world, 1), Err(AssetError::Unavailable));
    assert_eq!((seam.unload_label)(&world, "intro"), Err(AssetError::Unavailable));
    assert_eq!((seam.group_counts)(1), Err(AssetError::Unavailable));
    assert_eq!((seam.group_has_failed)(1), Err(AssetError::Unavailable));
    assert_eq!((seam.group_error_count)(1), Err(AssetError::Unavailable));
    assert_eq!((seam.group_error)(1, 0, &mut text), Err(AssetError::Unavailable));
    assert_eq!((seam.dispose_group)(1), Err(AssetError::Unavailable));

    assert_eq!(text, "caller's own");
    assert_eq!(bytes, vec![9, 9, 9]);
    assert_eq!(ids, vec![id]);
}

/// The label, group and dependency entries reach the installed seam with
/// their arguments, and a group handle asks it for everything it answers -
/// stopping its error list at the first error the seam refuses - and disposes
/// its group there when it drops.
#[test]
fn the_group_entries_reach_the_installed_seam() {
    let _ = drain_asked();
    let seam = sink_seam();
    let world = World::new();
    let id = AssetId::new();
    let mut ids = Vec::new();

    assert_eq!((seam.dependencies)(&world, id, &mut ids), Ok(()));
    assert_eq!(ids, vec![SINK_ASSET_ID]);
    assert_eq!((seam.dependents)(&world, id, &mut ids), Ok(()));
    assert_eq!(ids, vec![SINK_ASSET_ID, SINK_ASSET_ID]);
    assert_eq!((seam.load_label)(&world, "intro"), Ok(21));
    assert_eq!((seam.preload_label)(&world, "boot"), Ok(22));
    assert_eq!((seam.load_group)(&world, 3), Ok(23));
    assert_eq!((seam.unload_label)(&world, "intro"), Ok(4));

    let group = AssetGroupHandle::adopt(30, seam);
    assert_eq!(
        (group.total_count(), group.loaded_count(), group.failed_count()),
        (5, 3, 1)
    );
    assert!(!group.is_done());
    assert!(group.has_failed());
    assert_eq!(group.progress(), 0.25);
    assert_eq!(
        group.errors(),
        vec![AssetLoadError {
            id: SINK_ASSET_ID,
            message: "not UTF-8".to_string()
        }]
    );
    drop(group);

    assert_eq!(
        drain_asked(),
        vec![
            Asked::Dependencies(id),
            Asked::Dependents(id),
            Asked::LoadLabel("intro".to_string()),
            Asked::PreloadLabel("boot".to_string()),
            Asked::LoadGroup(3),
            Asked::UnloadLabel("intro".to_string()),
            Asked::GroupCounts(30),
            Asked::GroupCounts(30),
            Asked::GroupCounts(30),
            Asked::GroupCounts(30),
            Asked::GroupHasFailed(30),
            Asked::Progress(30),
            Asked::GroupErrorCount(30),
            Asked::GroupError(30, 0),
            Asked::GroupError(30, 1),
            Asked::DisposeGroup(30),
        ]
    );
}

/// A group handle the host no longer answers for reads as empty and done,
/// with nothing failed, rather than failing the script.
#[test]
fn a_group_handle_without_a_host_reads_as_empty() {
    let group = AssetGroupHandle::adopt(31, AssetSeam::unavailable());

    assert_eq!(
        (group.total_count(), group.loaded_count(), group.failed_count()),
        (0, 0, 0)
    );
    assert!(group.is_done());
    assert!(!group.has_failed());
    assert_eq!(group.progress(), 0.0);
    assert!(group.errors().is_empty());
}

/// The proof of routing: every one of the thirteen reaches the installed seam
/// with its arguments intact, and the six that answer with text or bytes fill
/// the caller's own buffer rather than handing back one of their own.
#[test]
fn every_entry_reaches_the_installed_seam() {
    let _ = drain_asked();
    let seam = sink_seam();
    let world = World::new();
    let id = AssetId::new();
    let mut text = String::new();
    let mut bytes = Vec::new();

    assert_eq!(seam.load_id(&world, id), Ok(9));
    assert_eq!(seam.get_loaded(&world, id, "acacia.loader.text"), Ok(Some(19)));
    assert_eq!(seam.resolve_key(&world, "note"), Ok(SINK_ASSET_ID));
    assert_eq!(seam.type_compatible(&world, id, "acacia.loader.text"), Ok(true));
    assert_eq!(seam.reload(&world, id, b"next"), Ok(()));
    assert_eq!(seam.resident_count(&world, "acacia.loader.text"), Ok(3));
    assert_eq!(seam.add_catalog(&world, &[1, 2]), Ok(()));
    assert_eq!(seam.asset_id(10), Ok(SINK_ASSET_ID));
    assert_eq!(seam.state(11), Ok(AssetState::Loading));
    assert_eq!(seam.progress(12), Ok(0.25));
    assert_eq!(seam.error_message(13, &mut text), Ok(true));
    assert_eq!(text, "the loader refused it");
    assert_eq!(seam.add_ref(14), Ok(()));
    assert_eq!(seam.release(15), Ok(()));
    assert_eq!(seam.binary_bytes(16, &mut bytes), Ok(()));
    assert_eq!(bytes, vec![1, 2, 3]);
    assert_eq!(seam.text(17, &mut text), Ok(()));
    assert_eq!(text, "payload");
    assert_eq!(seam.type_name(&world, id, &mut text), Ok(()));
    assert_eq!(text, "acacia.loader.text");
    assert_eq!(seam.path(&world, id, &mut text), Ok(()));
    assert_eq!(text, "assets/note.txt");
    assert_eq!(seam.raw_bytes(&world, id, &mut bytes), Ok(()));
    assert_eq!(bytes, b"type = \"Weapon\"");
    let handle = AssetHandle::<acacia_loader::Text>::adopt(18, SINK_ASSET_ID, seam);
    assert_eq!(handle.asset_ref(), acacia_core::AssetRef::new(SINK_ASSET_ID));
    assert_eq!(handle.asset(|value| value.text().len()), Ok(16));
    let mut slot = 0_u64;
    assert_eq!(crate::engine::store_loader_handle(&handle, &mut slot), Ok(()));
    assert_eq!(slot, 18);

    assert_eq!(
        drain_asked(),
        vec![
            Asked::LoadId(id),
            Asked::GetLoaded(id, "acacia.loader.text".to_string()),
            Asked::ResolveKey("note".to_string()),
            Asked::TypeCompatible(id, "acacia.loader.text".to_string()),
            Asked::Reload(id, 4),
            Asked::ResidentCount("acacia.loader.text".to_string()),
            Asked::AddCatalog(2),
            Asked::AssetId(10),
            Asked::State(11),
            Asked::Progress(12),
            Asked::ErrorMessage(13),
            Asked::AddRef(14),
            Asked::Release(15),
            Asked::BinaryBytes(16),
            Asked::Text(17),
            Asked::TypeName(id),
            Asked::Path(id),
            Asked::RawBytes(id),
            Asked::WithLoaded(18),
            Asked::StoreLoaderHandle(18),
        ]
    );
}

/// The one entry that leaves the buffer alone. A caller reading a run of
/// handles through one buffer must be able to tell "no error" from "an error
/// whose message happens to be empty", so absence is the `Ok(false)` answer and
/// never an emptied buffer.
#[test]
fn no_error_message_leaves_the_buffer_alone() {
    let _ = drain_asked();
    let seam = sink_seam();
    let mut text = String::from("the previous handle's message");

    assert_eq!(seam.error_message(MESSAGELESS_HANDLE, &mut text), Ok(false));
    assert_eq!(text, "the previous handle's message");
}

/// A game logs `{error}` without naming the type, so each code needs its own
/// plain message.
#[test]
fn every_asset_error_has_its_own_message() {
    let messages = [
        (AssetError::Unavailable, "assets are not available in this build"),
        (
            AssetError::NoAssetServer,
            "there is no asset server to load assets from",
        ),
        (AssetError::InvalidHandle, "the asset handle is not valid"),
        (AssetError::HandleReleased, "the asset handle was already released"),
        (AssetError::AssetIdNotFound, "no asset was found for that id or key"),
        (
            AssetError::NotLoaded,
            "the asset is not loaded, or is not of the type asked for",
        ),
        (AssetError::LoadFailed, "the asset failed to load"),
        (
            AssetError::WrongType,
            "the asset is of a different type than the one asked for",
        ),
        (AssetError::InvalidCatalog, "the asset catalog data is invalid"),
    ];

    for (error, message) in messages {
        assert_eq!(alloc::format!("{error}"), message);
    }
}

/// The seam an image with a table of its own builds: the entries reach the real
/// `acacia_scripting_core::assets`, so these pin the flattening and the buffer
/// protocol against the operations themselves rather than against a stand-in.
#[cfg(feature = "assets")]
mod local_seam {
    use alloc::sync::Arc;

    use acacia_loader::{AssetError as LoaderError, Handle, Text, UntypedHandle};
    use acacia_scripting_core::assets::alloc_asset_handle;

    use super::*;

    /// A handle already in the table, in whatever state `prepare` leaves it.
    fn tabled(prepare: impl FnOnce(&Handle<Text>)) -> u64 {
        let handle = Handle::<Text>::new(AssetId::new());
        prepare(&handle);
        alloc_asset_handle(UntypedHandle::from_typed(&handle))
    }

    #[test]
    fn borrowed_payload_stays_alive_during_reload_and_checks_the_requested_type() {
        let id = AssetId::new();
        let loader = Handle::<Text>::new(id);
        let raw = alloc_asset_handle(UntypedHandle::from_typed(&loader));
        let script = AssetHandle::<Text>::adopt(raw, id, AssetSeam::local());
        assert_eq!(script.asset_ref(), acacia_core::AssetRef::new(id));
        assert_eq!(script.asset(|_| ()), Err(AssetError::NotLoaded));
        assert!(acacia_loader::engine::handle_set_loading(&loader));
        assert!(acacia_loader::engine::handle_set_loaded(&loader, Text::new("before")));
        script
            .asset(|old| {
                assert!(acacia_loader::engine::handle_reload_with(&loader, Text::new("after")));
                assert_eq!(old.text(), "before");
                assert_eq!(script.asset(|new| new.text().len()), Ok(5));
            })
            .unwrap();
        AssetSeam::local().add_ref(raw).unwrap();
        let wrong = AssetHandle::<acacia_loader::Bytes>::adopt(raw, id, AssetSeam::local());
        assert_eq!(
            wrong.asset(|_| panic!("wrong payload type")),
            Err::<(), _>(AssetError::WrongType)
        );
        drop(wrong);
        drop(script);
        assert_eq!(acacia_loader::engine::handle_ref_count(&loader), 1);
    }

    /// Every failure a script can reach through these entries arrives as its
    /// own code: an empty world has no server, an unknown handle names nothing,
    /// and a live handle of the wrong payload type is not loaded.
    #[test]
    fn failures_arrive_flattened() {
        let seam = AssetSeam::local();
        let world = World::new();
        let id = AssetId::new();
        let unknown = u64::MAX;
        let mut text = String::new();
        let mut bytes = Vec::new();

        assert_eq!(
            flatten(AssetOpError::AssetKeyNotFound("missing".into())),
            AssetError::AssetIdNotFound
        );

        assert_eq!(seam.load_id(&world, id), Err(AssetError::NoAssetServer));
        assert_eq!(
            seam.get_loaded(&world, id, "acacia.loader.text"),
            Err(AssetError::NoAssetServer)
        );
        assert_eq!(seam.resolve_key(&world, "note"), Err(AssetError::NoAssetServer));
        assert_eq!(
            seam.type_compatible(&world, id, "acacia.loader.text"),
            Err(AssetError::NoAssetServer)
        );
        assert_eq!(seam.reload(&world, id, b"next"), Err(AssetError::NoAssetServer));
        assert_eq!(
            seam.resident_count(&world, "acacia.loader.text"),
            Err(AssetError::NoAssetServer)
        );
        assert_eq!(seam.add_catalog(&world, &[]), Err(AssetError::InvalidCatalog));
        assert_eq!(seam.type_name(&world, id, &mut text), Err(AssetError::NoAssetServer));
        assert_eq!(seam.path(&world, id, &mut text), Err(AssetError::NoAssetServer));
        assert_eq!(seam.raw_bytes(&world, id, &mut bytes), Err(AssetError::NoAssetServer));

        assert_eq!(seam.asset_id(unknown), Err(AssetError::InvalidHandle));
        assert_eq!(seam.state(unknown), Err(AssetError::InvalidHandle));
        assert_eq!(seam.add_ref(unknown), Err(AssetError::InvalidHandle));
        assert_eq!(seam.release(unknown), Err(AssetError::InvalidHandle));
        assert_eq!(seam.error_message(unknown, &mut text), Err(AssetError::InvalidHandle));

        let loaded = tabled(|handle| {
            assert!(acacia_loader::engine::handle_set_loading(handle));
            assert!(acacia_loader::engine::handle_set_loaded(handle, Text::new("hello")));
        });
        assert_eq!(seam.binary_bytes(loaded, &mut bytes), Err(AssetError::NotLoaded));
    }

    /// The state a script reads is the loader's own, carried across as the
    /// mirror, and the text payload lands in the caller's buffer with whatever
    /// the caller left in it gone.
    #[test]
    fn a_loaded_handle_reads_back_through_the_seam() {
        let seam = AssetSeam::local();
        let handle = tabled(|handle| {
            assert!(acacia_loader::engine::handle_set_loading(handle));
            assert!(acacia_loader::engine::handle_set_loaded(handle, Text::new("hello")));
        });
        let mut text = String::from("a longer answer from the previous handle");

        assert_eq!(seam.state(handle), Ok(AssetState::Loaded));
        assert_eq!(seam.progress(handle), Ok(1.0));
        assert_eq!(seam.error_message(handle, &mut text), Ok(false));
        assert_eq!(seam.text(handle, &mut text), Ok(()));
        assert_eq!(text, "hello");
        assert_eq!(seam.add_ref(handle), Ok(()));
        assert_eq!(seam.release(handle), Ok(()));
        assert_eq!(seam.release(handle), Ok(()));
    }

    /// A failed load reports its message into the caller's buffer, and the
    /// buffer holds that message and nothing else even when it arrived holding
    /// a longer one.
    #[test]
    fn a_failed_handle_replaces_the_buffer_with_its_message() {
        let seam = AssetSeam::local();
        let handle = tabled(|handle| {
            assert!(acacia_loader::engine::handle_set_loading(handle));
            assert!(acacia_loader::engine::handle_set_failed(
                handle,
                Arc::new(LoaderError::NotFound("note.txt".to_string()))
            ));
        });
        let mut text = String::from("a much longer message from the previous handle");

        assert_eq!(seam.state(handle), Ok(AssetState::Failed));
        assert_eq!(seam.error_message(handle, &mut text), Ok(true));
        assert_eq!(text, "asset not found: note.txt");
    }

    /// The host's own loader handle lands in a slot of the asset's type, and a
    /// slot of another type answers `WrongType` and keeps what it held.
    #[test]
    fn a_handle_stores_the_host_loader_handle_into_a_typed_slot() {
        let id = AssetId::new();
        let loader = Handle::<Text>::new(id);
        let raw = alloc_asset_handle(UntypedHandle::from_typed(&loader));
        let script = AssetHandle::<Text>::adopt(raw, id, AssetSeam::local());
        let mut slot = Handle::<Text>::new(AssetId::new());
        let mut other = Handle::<acacia_loader::Bytes>::new(AssetId::new());
        let other_id = other.id();

        assert_eq!(crate::engine::store_loader_handle(&script, &mut slot), Ok(()));
        assert_eq!(slot.id(), id);
        assert_eq!(
            crate::engine::store_loader_handle(&script, &mut other),
            Err(AssetError::WrongType)
        );
        assert_eq!(other.id(), other_id);
        drop(script);
        assert_eq!(
            crate::engine::store_loader_handle(
                &AssetHandle::<Text>::adopt(u64::MAX, id, AssetSeam::local()),
                &mut slot
            ),
            Err(AssetError::InvalidHandle)
        );
        assert_eq!(acacia_loader::engine::handle_ref_count(&loader), 2);
    }

    #[test]
    fn a_loader_handle_is_adopted_through_the_seam_that_made_the_context() {
        let id = AssetId::new();
        let handle = AssetHandle::<Text>::of_loader_handle(&41_u64, id, sink_seam()).unwrap();
        assert_eq!(handle.asset_ref().id(), id);
        assert_eq!(drain_asked(), [Asked::AdoptLoaderHandle]);
        assert_eq!(handle.state(), AssetState::Loading);
        assert_eq!(drain_asked(), [Asked::State(41)]);
        assert!(matches!(
            AssetHandle::<Text>::of_loader_handle(&"text", id, sink_seam()),
            Err(AssetError::WrongType)
        ));
    }

    /// An engine package's loader handle becomes a script handle that holds one
    /// reference in the table until it drops.
    #[test]
    fn a_loader_handle_becomes_a_script_handle_of_its_own() {
        let loader = Handle::<Text>::new(AssetId::new());
        let mut harness = crate::test_harness::ScriptHarness::new();
        let node = harness.spawn();
        let script = harness.ctx(node, |ctx| {
            crate::engine::adopt_loader_handle::<Text>(ctx, loader.id(), &UntypedHandle::from_typed(&loader)).unwrap()
        });

        assert_eq!(script.asset_ref().id(), loader.id());
        assert!(acacia_loader::engine::handle_set_loading(&loader));
        assert_eq!(script.state(), AssetState::Loading);
        assert_eq!(acacia_loader::engine::handle_ref_count(&loader), 2);
        drop(script);
        assert_eq!(acacia_loader::engine::handle_ref_count(&loader), 1);
        assert_eq!(
            (AssetSeam::local().adopt_loader_handle)(&loader),
            Err(AssetError::WrongType)
        );
    }

    #[test]
    fn is_done_and_has_failed_track_all_asset_states() {
        let id = AssetId::new();
        let loader = Handle::<Text>::new(id);
        let raw = alloc_asset_handle(UntypedHandle::from_typed(&loader));
        let handle = AssetHandle::<Text>::adopt(raw, id, AssetSeam::local());

        assert_eq!(handle.state(), AssetState::NotLoaded);
        assert!(!handle.is_loaded());
        assert!(!handle.is_done());
        assert!(!handle.has_failed());

        assert!(acacia_loader::engine::handle_set_loading(&loader));
        assert_eq!(handle.state(), AssetState::Loading);
        assert!(!handle.is_loaded());
        assert!(!handle.is_done());
        assert!(!handle.has_failed());

        assert!(acacia_loader::engine::handle_set_loaded(&loader, Text::new("ok")));
        assert_eq!(handle.state(), AssetState::Loaded);
        assert!(handle.is_loaded());
        assert!(handle.is_done());
        assert!(!handle.has_failed());

        let fail_id = AssetId::new();
        let fail_loader = Handle::<Text>::new(fail_id);
        let fail_raw = alloc_asset_handle(UntypedHandle::from_typed(&fail_loader));
        let fail_handle = AssetHandle::<Text>::adopt(fail_raw, fail_id, AssetSeam::local());
        assert!(acacia_loader::engine::handle_set_loading(&fail_loader));
        assert!(acacia_loader::engine::handle_set_failed(
            &fail_loader,
            Arc::new(LoaderError::NotFound("gone.txt".into()))
        ));
        assert_eq!(fail_handle.state(), AssetState::Failed);
        assert!(!fail_handle.is_loaded());
        assert!(fail_handle.is_done());
        assert!(fail_handle.has_failed());

        let missing = AssetHandle::<Text>::adopt(u64::MAX, AssetId::new(), AssetSeam::local());
        assert_eq!(missing.state(), AssetState::Missing);
        assert!(!missing.is_loaded());
        assert!(missing.is_done());
        assert!(missing.has_failed());
    }
}
