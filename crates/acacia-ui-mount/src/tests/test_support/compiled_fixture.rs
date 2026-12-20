use acacia_ui_core::compiled::*;
use acacia_ui_core::{DomNodeKind, DomTree};
use acacia_ui_style::Stylesheet;

pub fn from_dom(dom: DomTree, sheets: Vec<Stylesheet>) -> CompiledUIDocument {
    let mut strings = CompiledStringsBuilder::new();
    let source = strings.intern("tests/fixture.html");
    let nodes = dom
        .nodes
        .iter()
        .map(|node| CompiledNode {
            parent: node.parent.map(CompiledNodeId::new),
            instance: None,
            kind: match &node.kind {
                DomNodeKind::Text(text) => CompiledNodeKind::Text(strings.intern(text)),
                DomNodeKind::Element => CompiledNodeKind::Element(CompiledElement {
                    tag: strings.intern(&node.tag),
                    dom_id: node.id.as_deref().map(|id| strings.intern(id)),
                    local_id: node.local_id.as_deref().map(|id| strings.intern(id)),
                    classes: node.classes.iter().map(|class| strings.intern(class)).collect(),
                    attributes: node
                        .attributes
                        .iter()
                        .map(|(name, value)| CompiledAttribute {
                            name: strings.intern(name),
                            value: strings.intern(value),
                        })
                        .collect(),
                    inline_style: node.inline_style.clone(),
                    on_events: node.on_events,
                    stop_events: node.stop_events,
                    capture_events: node.capture_events,
                    capture_stop_events: node.capture_stop_events,
                    is_select_picker: node.is_select_picker,
                    children: node.children.iter().copied().map(CompiledNodeId::new).collect(),
                }),
            },
        })
        .collect();
    let text_slots = crate::mounted::compiled::derived_text_slots(&dom)
        .into_iter()
        .map(|slot| CompiledTextSlot {
            element: CompiledNodeId::new(slot.element),
            text: slot.text.map(CompiledNodeId::new),
        })
        .collect();
    let mut rules = Vec::new();
    let mut keyframes = Vec::new();
    let mut font_faces = Vec::new();
    let mut layer_order = Vec::new();
    let mut next_anon = 0u32;
    for sheet in sheets {
        let anon_base = next_anon;
        let mut max_anon = 0u32;
        let remap = |path: &[acacia_ui_style::LayerSegment], max_anon: &mut u32| {
            path.iter()
                .map(|seg| match seg {
                    acacia_ui_style::LayerSegment::Named(name) => acacia_ui_style::LayerSegment::Named(name.clone()),
                    acacia_ui_style::LayerSegment::Anonymous(id) => {
                        *max_anon = (*max_anon).max(id.saturating_add(1));
                        acacia_ui_style::LayerSegment::Anonymous(anon_base.saturating_add(*id))
                    }
                })
                .collect()
        };
        for decl in sheet.layer_order {
            layer_order.push(acacia_ui_style::LayerDeclaration {
                path: remap(&decl.path, &mut max_anon),
                condition: decl.condition,
            });
        }
        for rule in sheet.rules {
            let layer = remap(&rule.layer, &mut max_anon);
            for selector in rule.selectors {
                rules.push(CompiledStyleRule {
                    selector,
                    order: rules.len() as u32,
                    condition: rule.condition.clone(),
                    containers: rule.containers.clone(),
                    layer: layer.clone(),
                    declarations: rule.declarations.clone(),
                });
            }
        }
        next_anon = next_anon.saturating_add(max_anon);
        keyframes.extend(sheet.keyframes.into_iter().map(|rule| {
            CompiledKeyframes {
                name: strings.intern(&rule.name),
                blocks: rule
                    .blocks
                    .into_iter()
                    .map(|block| CompiledKeyframeBlock {
                        offsets: block.offsets,
                        declarations: block.declarations,
                    })
                    .collect(),
            }
        }));
        font_faces.extend(sheet.font_faces.into_iter().map(|face| CompiledFontFace {
            family: strings.intern(&face.family),
            src: strings.intern(&face.src),
            weight: face.weight,
            style: face.style,
        }));
    }
    let local_ids = dom
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(index, node)| {
            Some(CompiledLocalId {
                name: strings.intern(node.local_id.as_deref()?),
                element: CompiledNodeId::new(index as u32),
            })
        })
        .collect();
    CompiledUIDocument::new(CompiledUIDocumentParts {
        strings: strings.finish(),
        nodes,
        root: CompiledNodeId::new(dom.root),
        rules,
        keyframes,
        font_faces,
        layer_order,
        text_slots,
        local_ids,
        instances: Vec::new(),
        stylesheet_links: Vec::new(),
        binding_slots: Vec::new(),
        bindings: Vec::new(),
        item_templates: Vec::new(),
        item_bindings: Vec::new(),
        collection_views: Vec::new(),
        collection_fields: Vec::new(),
        tables: Vec::new(),
        packages: Vec::new(),
        package_elements: Vec::new(),
        manifest_digest: acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap().digest(),
        source: CompiledSource {
            document: source,
            locations: vec![
                acacia_ui_core::compiled::CompiledSourceLocation {
                    document: source,
                    line: 1
                };
                dom.nodes.len()
            ],
        },
    })
    .expect("fixture tables validate")
}

pub fn dom(document: &CompiledUIDocument) -> DomTree {
    crate::mounted::compiled::MountSeed::from_compiled(document, None).dom
}
