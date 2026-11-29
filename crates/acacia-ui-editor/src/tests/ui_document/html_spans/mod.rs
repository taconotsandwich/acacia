use super::{
    HtmlSpanError, InsertPosition, delete_element, duplicate_element, insert_element,
    insert_into_body, move_element, remove_attribute, set_attribute, set_text,
};
use crate::ui_document::{check, element_children, element_with_local_id, local_id, ui_source};

// --- helpers -------------------------------------------------------------

/// Longest common prefix and suffix stripped away, leaving the one region that
/// differs between `a` and `b`. Proves that a single splice touched exactly one
/// contiguous span: the returned pair is (original span text, replacement text).
fn diff_region<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let max = ab.len().min(bb.len());
    let mut prefix = 0;
    while prefix < max && ab[prefix] == bb[prefix] {
        prefix += 1;
    }
    while prefix > 0 && !a.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let mut suffix = 0;
    while suffix < max - prefix && ab[ab.len() - 1 - suffix] == bb[bb.len() - 1 - suffix] {
        suffix += 1;
    }
    let mut a_end = a.len() - suffix;
    let mut b_end = b.len() - suffix;
    while a_end > prefix && (!a.is_char_boundary(a_end) || !b.is_char_boundary(b_end)) {
        a_end -= 1;
        b_end -= 1;
    }
    (&a[prefix..a_end], &b[prefix..b_end])
}

/// Every authoring identity in the document, in source order.
fn document_ids(markup: &str) -> Vec<String> {
    let source = ui_source(markup);
    (0..source.nodes().len() as u32)
        .filter_map(|index| local_id(&source, index).map(str::to_owned))
        .collect()
}

/// The authoring identities of `element_id`'s element children, in order.
fn child_ids(markup: &str, element_id: &str) -> Vec<String> {
    let source = ui_source(markup);
    let Some(element) = element_with_local_id(&source, element_id) else {
        panic!("document has no element `{element_id}`");
    };
    element_children(&source, element)
        .filter_map(|child| local_id(&source, child).map(str::to_owned))
        .collect()
}

/// A small, self-contained authoring document used for the focused op tests.
const SMALL: &str = r##"<!doctype html>
<!-- small hud fixture -->
<html>
  <head>
    <style>
      #panel { padding: 8px; }
      .primary { color: #fff; }
    </style>
  </head>
  <body>
    <panel data-acacia-id="panel" id="panel" class="root">
      <label data-acacia-id="title" class="primary">Title</label>
      <button data-acacia-id="start" class="primary">Start</button>
      <button data-acacia-id="quit">Quit</button>
    </panel>
  </body>
</html>
"##;

// --- set_attribute -------------------------------------------------------

mod attributes_text;
mod fixtures_fuzz;
mod insertion_deletion;
mod movement_duplication;

// --- large fixture + randomized round trip ------------------------------

/// A tiny deterministic PRNG (SplitMix64) so the randomized sequence is
/// reproducible without pulling in a dependency.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

fn pick_position(rng: &mut Rng) -> InsertPosition {
    match rng.below(3) {
        0 => InsertPosition::Before,
        1 => InsertPosition::After,
        _ => InsertPosition::Into,
    }
}

/// A synthetic, multi-hundred-line HUD document: nested panels, buttons with
/// classes, an inline `<style>` block with a comment, a doctype, and body
/// comments. Written by hand for these tests; not copied from any project.
const HUD: &str = r##"<!doctype html>
<!-- synthetic browser-quest-style HUD fixture -->
<html>
  <head>
    <style>
      /* keep this comment verbatim */
      #hud-root { display: flex; flex-direction: column; }
      .panel { padding: 8px; background-color: rgba(20, 20, 20, 0.8); }
      .bar { height: 12px; border-radius: 4px; }
      .bar.health { background-color: #d33; }
      .bar.mana { background-color: #36c; }
      .label { color: #ffffff; font-size: 14px; }
      .button { min-width: 96px; cursor: pointer; }
      .slot { width: 48px; height: 48px; }
      .row { display: flex; gap: 6px; }
    </style>
  </head>
  <body>
    <panel data-acacia-id="hud-root" id="hud-root" class="panel root">
      <!-- top status bar -->
      <panel data-acacia-id="top-bar" class="panel row">
        <label data-acacia-id="health-label" class="label">Health</label>
        <div data-acacia-id="health-bar" class="bar health"></div>
        <label data-acacia-id="mana-label" class="label">Mana</label>
        <div data-acacia-id="mana-bar" class="bar mana"></div>
        <span data-acacia-id="level" class="label">Level 1</span>
      </panel>
      <!-- minimap -->
      <panel data-acacia-id="minimap-panel" class="panel">
        <div data-acacia-id="minimap" class="minimap"></div>
        <img data-acacia-id="minimap-frame" class="frame" src="ui/minimap.png" />
      </panel>
      <!-- inventory grid -->
      <panel data-acacia-id="inventory" class="panel">
        <label data-acacia-id="inventory-title" class="label">Inventory</label>
        <panel data-acacia-id="inventory-grid" class="row">
          <panel data-acacia-id="slot-1" class="slot">
            <img data-acacia-id="slot-icon-1" class="icon" src="ui/items/sword.png" />
            <span data-acacia-id="slot-count-1" class="label">1</span>
          </panel>
          <panel data-acacia-id="slot-2" class="slot">
            <img data-acacia-id="slot-icon-2" class="icon" src="ui/items/shield.png" />
            <span data-acacia-id="slot-count-2" class="label">1</span>
          </panel>
          <panel data-acacia-id="slot-3" class="slot">
            <img data-acacia-id="slot-icon-3" class="icon" src="ui/items/potion.png" />
            <span data-acacia-id="slot-count-3" class="label">4</span>
          </panel>
          <panel data-acacia-id="slot-4" class="slot">
            <img data-acacia-id="slot-icon-4" class="icon" src="ui/items/bow.png" />
            <span data-acacia-id="slot-count-4" class="label">1</span>
          </panel>
          <panel data-acacia-id="slot-5" class="slot">
            <img data-acacia-id="slot-icon-5" class="icon" src="ui/items/gem.png" />
            <span data-acacia-id="slot-count-5" class="label">9</span>
          </panel>
          <panel data-acacia-id="slot-6" class="slot">
            <img data-acacia-id="slot-icon-6" class="icon" src="ui/items/key.png" />
            <span data-acacia-id="slot-count-6" class="label">2</span>
          </panel>
        </panel>
      </panel>
      <!-- achievements list -->
      <panel data-acacia-id="achievements" class="panel">
        <label data-acacia-id="achievements-title" class="label">Achievements</label>
        <panel data-acacia-id="ach-1" class="row">
          <label data-acacia-id="ach-name-1" class="label">Explorer</label>
          <label data-acacia-id="ach-desc-1" class="label">Visit 10 zones</label>
        </panel>
        <panel data-acacia-id="ach-2" class="row">
          <label data-acacia-id="ach-name-2" class="label">Collector</label>
          <label data-acacia-id="ach-desc-2" class="label">Find 20 items</label>
        </panel>
        <panel data-acacia-id="ach-3" class="row">
          <label data-acacia-id="ach-name-3" class="label">Slayer</label>
          <label data-acacia-id="ach-desc-3" class="label">Defeat the boss</label>
        </panel>
        <panel data-acacia-id="ach-4" class="row">
          <label data-acacia-id="ach-name-4" class="label">Survivor</label>
          <label data-acacia-id="ach-desc-4" class="label">Reach level 20</label>
        </panel>
        <panel data-acacia-id="ach-5" class="row">
          <label data-acacia-id="ach-name-5" class="label">Merchant</label>
          <label data-acacia-id="ach-desc-5" class="label">Sell 50 items</label>
        </panel>
      </panel>
      <!-- chat dock -->
      <panel data-acacia-id="chat" class="panel">
        <div data-acacia-id="chat-log" class="log"></div>
        <input data-acacia-id="chat-input" class="input" type="text" placeholder="Say something..." />
        <button data-acacia-id="chat-send" class="button primary">Send</button>
      </panel>
      <!-- action bar buttons -->
      <panel data-acacia-id="action-bar" class="panel row">
        <button data-acacia-id="btn-1" class="button">Attack</button>
        <button data-acacia-id="btn-2" class="button">Defend</button>
        <button data-acacia-id="btn-3" class="button">Cast</button>
        <button data-acacia-id="btn-4" class="button">Item</button>
        <button data-acacia-id="btn-5" class="button">Flee</button>
        <button data-acacia-id="btn-6" class='button'>Rest</button>
      </panel>
    </panel>
  </body>
</html>
"##;
