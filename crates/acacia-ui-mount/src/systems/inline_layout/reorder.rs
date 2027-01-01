//! Lines put in visual order (UAX #9 L1 and L2).
//!
//! A line is shaped a piece at a time, each piece in source order, with the
//! edges of the inline boxes it opens and closes between them. Once its
//! pieces are placed, a line that holds right to left text is laid out
//! again: what it holds is ordered by the levels its text resolved to over
//! the whole context, and each inline box takes its edges on the sides the
//! new order leaves it (CSS Writing Modes 3 §2.4.3). A box the reordering
//! splits on a line becomes one stretch per piece of it left standing
//! together; its start edge goes on the stretch it starts at on its first
//! line and its end edge on the one it ends at on its last.

use std::collections::HashMap;

use unicode_bidi::{BidiClass, BidiInfo, Level};

use crate::systems::geometry::stacking::BoxKey;

use super::bidi::BidiText;
use super::edges::Edge;
use super::lines::{BoxPart, LineResolver};

/// What a line holds, one cluster, box or empty box at a time.
enum Content {
    /// The glyphs of one cluster of text.
    Glyphs(Vec<usize>),
    /// An atomic inline box.
    Box(usize),
    /// Inline boxes that hold no text.
    Empty(usize),
}

struct Atom {
    /// Where it sits in the bidi paragraph.
    at: usize,
    content: Content,
    /// The inline boxes it is in, outermost first.
    owners: Vec<BoxKey>,
    level: u8,
}

impl LineResolver<'_, '_> {
    /// Put every line in visual order, with each inline box's edges on the
    /// sides it has there.
    pub(super) fn reorder_lines(&mut self, bidi: &BidiText) {
        let mut atoms: Vec<Vec<Atom>> = (0..self.lines.len()).map(|_| Vec::new()).collect();
        let mut clusters: HashMap<(usize, usize), usize> = HashMap::new();
        for (index, glyph) in self.glyphs.iter().enumerate() {
            let line = &mut atoms[glyph.line];
            match clusters.get(&(glyph.line, glyph.at)) {
                Some(&atom) => {
                    if let Content::Glyphs(glyphs) = &mut line[atom].content {
                        glyphs.push(index);
                    }
                }
                None => {
                    clusters.insert((glyph.line, glyph.at), line.len());
                    let mut owners = glyph.owners.clone();
                    // The text's own node breaks into stretches as its boxes
                    // do, so its fragments follow what it is drawn as.
                    let node = BoxKey::Element(glyph.node);
                    if !owners.contains(&node) {
                        owners.push(node);
                    }
                    line.push(Atom {
                        at: glyph.at,
                        content: Content::Glyphs(vec![index]),
                        owners,
                        level: bidi.level(glyph.at),
                    });
                }
            }
        }
        for (index, placed) in self.boxes.iter().enumerate() {
            atoms[placed.line].push(Atom {
                at: placed.at,
                content: Content::Box(index),
                owners: placed.owners.clone(),
                level: bidi.level(placed.at),
            });
        }
        for (index, empty) in self.empty_fragments.iter().enumerate() {
            atoms[empty.line].push(Atom {
                at: empty.at,
                content: Content::Empty(index),
                owners: empty.owners.clone(),
                level: 0,
            });
        }
        for (line, mut line_atoms) in atoms.into_iter().enumerate() {
            if line_atoms.is_empty() {
                continue;
            }
            // Source order; an empty box sits before the text that follows
            // it at the same place.
            line_atoms.sort_by_key(|atom| (atom.at, !matches!(atom.content, Content::Empty(_))));
            resolve_line_levels(&mut line_atoms, bidi);
            self.place_line(line, &line_atoms);
        }
    }

    /// Lay `atoms`, the content of `line` in source order, out left to
    /// right in visual order from where the line starts.
    fn place_line(&mut self, line: usize, atoms: &[Atom]) {
        let levels: Vec<Level> = atoms.iter().map(|atom| Level::from(atom.level)).collect();
        let order = BidiInfo::reorder_visual(&levels);
        let mut leftmost: HashMap<BoxKey, usize> = HashMap::new();
        let mut rightmost: HashMap<BoxKey, usize> = HashMap::new();
        for (visual, &logical) in order.iter().enumerate() {
            for &owner in &atoms[logical].owners {
                leftmost.entry(owner).or_insert(visual);
                rightmost.insert(owner, visual);
            }
        }

        let mut cursor = self.lines[line].indent;
        // The boxes the content placed last is in, outermost first, each
        // with where its current stretch started and its left edge.
        let mut open: Vec<(BoxKey, usize, Edge)> = Vec::new();
        for visual in 0..=order.len() {
            let owners: &[BoxKey] = order.get(visual).map_or(&[], |&logical| &atoms[logical].owners);
            let common = open
                .iter()
                .zip(owners)
                .take_while(|((open, _, _), owner)| open == *owner)
                .count();
            for (owner, start, left) in open.drain(common..).rev() {
                let edge = self.owner_edge(owner);
                let [_, right] = edge.sides(self.edge_flags(owner, line), false, rightmost[&owner] + 1 == visual);
                cursor += right.bp + right.margin;
                self.parts.entry((owner, line)).or_default().push(BoxPart {
                    visual: start..visual,
                    sides: [left, right],
                });
            }
            for &owner in &owners[common..] {
                let edge = self.owner_edge(owner);
                let [left, _] = edge.sides(self.edge_flags(owner, line), leftmost[&owner] == visual, false);
                cursor += left.margin + left.bp;
                open.push((owner, visual, left));
            }
            if let Some(&logical) = order.get(visual) {
                cursor = self.place_atom(&atoms[logical], visual, cursor);
            }
        }
    }

    /// Place `atom` at visual position `visual`, starting at `x`, and
    /// return where it ends.
    fn place_atom(&mut self, atom: &Atom, visual: usize, x: f32) -> f32 {
        match &atom.content {
            Content::Glyphs(glyphs) => {
                let start = glyphs
                    .iter()
                    .map(|&index| self.glyphs[index].glyph.layout_x)
                    .fold(f32::INFINITY, f32::min);
                let end = glyphs
                    .iter()
                    .map(|&index| self.glyphs[index].glyph.layout_x + self.glyphs[index].glyph.advance_width)
                    .fold(f32::NEG_INFINITY, f32::max);
                let shift = x - start;
                for &index in glyphs {
                    let placed = &mut self.glyphs[index];
                    placed.glyph.layout_x += shift;
                    placed.glyph.x += shift;
                    placed.glyph.bidi_level = atom.level;
                    placed.visual = Some(visual);
                }
                x + (end - start)
            }
            Content::Box(index) => {
                let placed = &mut self.boxes[*index];
                placed.rect = acacia_core::engine::rect(
                    x + placed.metrics.margin_left,
                    placed.rect.y(),
                    placed.rect.width(),
                    placed.rect.height(),
                );
                placed.visual = Some(visual);
                placed.rect.x() + placed.rect.width() + placed.metrics.margin_right
            }
            Content::Empty(index) => {
                let empty = &mut self.empty_fragments[*index];
                empty.rect = acacia_core::engine::rect(x, empty.rect.y(), empty.rect.width(), empty.rect.height());
                empty.visual = Some(visual);
                x
            }
        }
    }

    fn edge_flags(&self, owner: BoxKey, line: usize) -> super::edges::EdgeFlags {
        self.applied_edges.get(&(owner, line)).copied().unwrap_or_default()
    }
}

/// Settle the levels of `atoms`, a line's content in source order, for
/// reordering: white space that ends the line or comes before a tab goes
/// to the paragraph's level, as do tabs (UAX #9 L1), and an empty box
/// takes the level of the content after it, or before it at the end.
fn resolve_line_levels(atoms: &mut [Atom], bidi: &BidiText) {
    let Some(first) = atoms.first() else {
        return;
    };
    let paragraph = bidi.paragraph_level(first.at).number();
    let mut trailing = true;
    for atom in atoms.iter_mut().rev() {
        match atom.content {
            Content::Empty(_) => {}
            Content::Box(_) => trailing = false,
            Content::Glyphs(_) => match bidi.class(atom.at) {
                BidiClass::S | BidiClass::B => {
                    atom.level = paragraph;
                    trailing = true;
                }
                BidiClass::WS if trailing => atom.level = paragraph,
                _ => trailing = false,
            },
        }
    }
    let is_empty = |atom: &Atom| matches!(atom.content, Content::Empty(_));
    let mut after = None;
    for index in (0..atoms.len()).rev() {
        if !is_empty(&atoms[index]) {
            after = Some(atoms[index].level);
            continue;
        }
        atoms[index].level = after.unwrap_or_else(|| {
            atoms[..index]
                .iter()
                .rev()
                .find(|atom| !is_empty(atom))
                .map_or(paragraph, |atom| atom.level)
        });
    }
}
