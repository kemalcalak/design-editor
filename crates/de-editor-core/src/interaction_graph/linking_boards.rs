//! Which boards of a page can hold a prototype link once their instances
//! are expanded. Expanding is the costly part (a board is copied and every
//! instance rebuilt), and most boards show no link. A board that is named
//! here for nothing only costs its expansion.

use std::collections::{HashMap, HashSet};

use jian_ops_schema::node::{PenNode, RefNode};
use jian_ops_schema::PenDocument;
use serde_json::Value;

use crate::pen_node_ext::PenNodeExt;
use crate::ref_resolve::first_nodes;

/// What a subtree says without looking its components up.
#[derive(Default)]
struct Facts<'a> {
    links: bool,
    /// The components its instances name.
    targets: HashSet<&'a str>,
}

impl<'a> Facts<'a> {
    fn of(node: &'a PenNode) -> Self {
        let mut facts = Self::default();
        facts.add(node);
        facts
    }

    fn add(&mut self, node: &'a PenNode) {
        // A set shows a variant its instances pick: not followed here.
        self.links |=
            node.events().is_some() || crate::component_set::component_set_of(node).is_some();
        if let PenNode::Ref(reference) = node {
            self.links |= may_bring_links(reference);
            self.targets.insert(reference.target.as_str());
        }
        for child in node.children().into_iter().flatten() {
            self.add(child);
        }
    }
}

/// Whether what the instance itself writes over its component can hold a
/// handler, or put another node or component in place.
fn may_bring_links(reference: &RefNode) -> bool {
    fn may_link(value: &Value) -> bool {
        match value {
            Value::Object(map) => map
                .iter()
                .any(|(key, value)| is_structural(key) || may_link(value)),
            Value::Array(items) => items.iter().any(may_link),
            _ => false,
        }
    }
    fn is_structural(key: &str) -> bool {
        key.contains("events") || matches!(key, "ref" | "type" | "children" | "descendants")
    }
    reference.props.is_some()
        || reference
            .descendants
            .iter()
            .flatten()
            .any(|(key, value)| key.contains("events") || may_link(value))
}

/// The nodes of `roots` that can hold a link, in order.
pub(super) fn linking_boards<'a>(doc: &'a PenDocument, roots: &'a [PenNode]) -> Vec<&'a PenNode> {
    let boards: Vec<(&PenNode, Facts)> = roots.iter().map(|root| (root, Facts::of(root))).collect();
    let mut components: HashMap<&str, Facts> = HashMap::new();
    let mut wanted: HashSet<&str> = boards
        .iter()
        .filter(|(_, facts)| !facts.links)
        .flat_map(|(_, facts)| facts.targets.iter().copied())
        .collect();
    while !wanted.is_empty() {
        let found = first_nodes(doc, &wanted);
        let mut nested = HashSet::new();
        for id in wanted {
            let facts = found.get(id).map_or_else(
                // Not a plain node: leave it to the expansion.
                || Facts {
                    links: true,
                    ..Facts::default()
                },
                |node| Facts::of(node),
            );
            nested.extend(facts.targets.iter().copied());
            components.insert(id, facts);
        }
        nested.retain(|id| !components.contains_key(id));
        wanted = nested;
    }
    // A component links when one it shows does.
    loop {
        let more: Vec<&str> = components
            .iter()
            .filter(|(_, facts)| !facts.links && any_links(facts, &components))
            .map(|(id, _)| *id)
            .collect();
        if more.is_empty() {
            break;
        }
        for id in more {
            components.entry(id).and_modify(|facts| facts.links = true);
        }
    }
    boards
        .into_iter()
        .filter(|(_, facts)| facts.links || any_links(facts, &components))
        .map(|(root, _)| root)
        .collect()
}

fn any_links(facts: &Facts, components: &HashMap<&str, Facts>) -> bool {
    facts
        .targets
        .iter()
        .any(|id| components.get(id).is_some_and(|component| component.links))
}
