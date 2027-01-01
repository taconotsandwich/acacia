use super::*;
use acacia_editor::state::AssetEntry;

fn model(id: &str, fp: &str, path: &str) -> AssetEntry {
    AssetEntry::new(id, "hero", "acacia.asset.model", path).with_import_action_sha256(fp)
}

fn node(path: &str) -> AssetEntry {
    AssetEntry::new("node", "hero", "acacia.node.nodeasset", path)
}

#[test]
fn only_models_with_a_node_sibling_are_renderable() {
    let assets = vec![
        model("m1", "fp", "assets/hero.fbx"),
        node("assets/hero.fbx#node.acacia"),
        // Bare mesh with no sibling: not renderable (would draw blank).
        model("m2", "fp", "assets/bare.glb"),
        // A texture is never a thumbnail target.
        AssetEntry::new("t", "albedo", "acacia.image.texture", "assets/albedo.png"),
    ];
    let targets = imported_model_targets(&assets);
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].asset_id, "m1");
    assert_eq!(targets[0].instance_path, "assets/hero.fbx#node.acacia");
}

#[test]
fn stale_mesh_kind_dispatches_like_model() {
    // The unified importer reports "acacia.asset.model", but a stale build-layer entry may
    // still say "acacia.mesh.mesh"; both are renderable when the sibling exists.
    let assets = vec![
        AssetEntry::new("m", "hero", "acacia.mesh.mesh", "assets/hero.fbx"),
        node("assets/hero.fbx#node.acacia"),
    ];
    assert_eq!(imported_model_targets(&assets).len(), 1);
}

#[test]
fn enqueue_skips_cached_and_deduplicates() {
    let mut queue = ThumbnailQueue::new();
    let assets = vec![
        model("m1", "fp", "assets/a.fbx"),
        node("assets/a.fbx#node.acacia"),
        model("m2", "fp", "assets/b.fbx"),
        node("assets/b.fbx#node.acacia"),
    ];
    let targets = imported_model_targets(&assets);

    // m1 already has a render; only m2 is enqueued.
    let cached: HashSet<ThumbnailKey> = [("m1".to_string(), "fp".to_string())].into();
    queue.enqueue_missing(&targets, |key| cached.contains(key));
    assert_eq!(queue.pending_ids(), vec!["m2".to_string()]);

    // A second pass does not double-enqueue m2 (already queued).
    queue.enqueue_missing(&targets, |key| cached.contains(key));
    assert_eq!(queue.pending_ids(), vec!["m2".to_string()]);
}

#[test]
fn failed_keys_are_not_retried_until_the_action_digest_changes() {
    let mut queue = ThumbnailQueue::new();
    let assets = vec![model("m1", "fp1", "assets/a.fbx"), node("assets/a.fbx#node.acacia")];
    let targets = imported_model_targets(&assets);
    queue.enqueue_missing(&targets, |_| false);
    let target = queue.pending.pop_front().unwrap();
    mark_failed(&mut queue.queued, &mut queue.failed, &target, "boom".into());

    // Same action digest: the failed model is not re-enqueued (no retry-loop).
    queue.enqueue_missing(&targets, |_| false);
    assert!(queue.pending.is_empty());

    // A reimport (new action digest => new key) clears the failure and retries.
    let reimported = vec![model("m1", "fp2", "assets/a.fbx"), node("assets/a.fbx#node.acacia")];
    let reimported = imported_model_targets(&reimported);
    queue.enqueue_missing(&reimported, |_| false);
    assert_eq!(queue.pending_ids(), vec!["m1".to_string()]);
}

#[test]
fn invalidating_imported_content_drops_all_queue_state_and_rescans_immediately() {
    let mut queue = ThumbnailQueue::new();
    let assets = vec![
        model("m1", "fp1", "assets/a.fbx"),
        node("assets/a.fbx#node.acacia"),
        model("m2", "fp2", "assets/b.fbx"),
        node("assets/b.fbx#node.acacia"),
    ];
    let targets = imported_model_targets(&assets);
    queue.enqueue_missing(&targets, |_| false);
    queue.failed.insert(("old".to_string(), "fp".to_string()));
    queue.dirty = false;

    queue.invalidate_all();

    assert!(queue.pending.is_empty());
    assert!(queue.queued.is_empty());
    assert!(queue.failed.is_empty());
    assert!(queue.dirty);
}

#[test]
fn enqueue_returns_the_live_key_set_for_eviction() {
    let mut queue = ThumbnailQueue::new();
    let assets = vec![model("m1", "fp", "assets/a.fbx"), node("assets/a.fbx#node.acacia")];
    let targets = imported_model_targets(&assets);
    let live = queue.enqueue_missing(&targets, |_| false);
    assert!(live.contains(&("m1".to_string(), "fp".to_string())));
    assert_eq!(live.len(), 1);
}

#[test]
fn finish_capture_requires_exact_rgba_byte_length() {
    let mut queue = ThumbnailQueue::new();
    let target = ImportedModelTarget {
        asset_id: "m1".to_string(),
        import_action_sha256: "fp".to_string(),
        instance_path: "assets/a.fbx#node.acacia".to_string(),
    };
    let in_flight_bad = InFlight {
        target: target.clone(),
        completed: 1,
        last_frame: Some(vec![0u8; 8]),
    };
    assert!(finish_capture(&mut queue, in_flight_bad, [2, 2]).is_none());

    queue = ThumbnailQueue::new();
    let in_flight_good = InFlight {
        target,
        completed: 1,
        last_frame: Some(vec![0u8; 16]),
    };
    let rendered = finish_capture(&mut queue, in_flight_good, [2, 2]).unwrap();
    assert_eq!(rendered.pixels.len(), 16);
}

#[test]
fn a_model_to_draw_again_leaves_the_drawn_ones_and_asks_for_a_rescan() {
    let mut thumbnails = ModelThumbnails::new(None);
    let key = |id: &str| (id.to_string(), "fp".to_string());
    thumbnails.cached = [key("dropped"), key("held")].into();
    thumbnails.queue.dirty = false;

    thumbnails.draw_again(&[key("dropped")].into());

    assert_eq!(thumbnails.cached, [key("held")].into());
    assert!(thumbnails.queue.dirty);
}
