use super::*;
use crate::interaction_fixture::{document, APP_PAGE, KIT_PAGE, SITE_PAGE};

fn link<'a>(graph: &'a FlowGraph, from: &str, trigger: InteractionTrigger) -> &'a FlowLink {
    graph
        .links
        .iter()
        .find(|l| l.from == from && l.trigger == trigger)
        .unwrap_or_else(|| panic!("no {trigger:?} link from {from} in {:#?}", graph.links))
}

#[test]
fn screens_are_listed_on_every_page_with_the_start_screens_marked() {
    let graph = flow_graph(&document(), None);
    let screens: Vec<_> = graph
        .screens
        .iter()
        .map(|s| {
            (
                s.page_id.as_str(),
                s.route.as_str(),
                s.node_id.as_str(),
                s.entry,
            )
        })
        .collect();
    assert_eq!(
        screens,
        vec![
            (SITE_PAGE, "/", "home", true),
            (SITE_PAGE, "/pricing", "pricing", false),
            (APP_PAGE, "/", "dash", true),
        ]
    );
}

#[test]
fn a_navigate_resolves_to_its_screen_on_the_same_page() {
    let graph = flow_graph(&document(), None);
    let tap = link(&graph, "hero-link", InteractionTrigger::Tap);
    assert_eq!(tap.action, FlowAction::Navigate);
    assert_eq!(tap.to.as_deref(), Some("/pricing"));
    assert_eq!(tap.transition, Some("fade"));
    assert_eq!(tap.target_id.as_deref(), Some("pricing"));
    assert_eq!(tap.target_name.as_deref(), Some("Pricing"));
    assert_eq!(tap.from_name, "Get started");
    assert!(tap.broken.is_none());
    let hover = link(&graph, "hero-link", InteractionTrigger::Hover);
    assert_eq!(hover.action, FlowAction::Back);
}

#[test]
fn an_unmarked_board_answers_to_the_route_its_name_makes() {
    let graph = flow_graph(&document(), Some(SITE_PAGE));
    let tap = link(&graph, "about-link", InteractionTrigger::Tap);
    assert_eq!(tap.target_id.as_deref(), Some("about"));
    assert!(tap.broken.is_none());
}

#[test]
fn broken_links_say_why() {
    let graph = flow_graph(&document(), None);
    let old = link(&graph, "old-link", InteractionTrigger::Tap);
    assert_eq!(old.broken.as_deref(), Some("no screen with this route"));
    assert_eq!(old.transition, Some("slide"));
    // The app page has no /pricing; the site page does, but Preview
    // routes within one page.
    let cross = link(&graph, "to-site", InteractionTrigger::Tap);
    let reason = cross.broken.as_deref().expect("broken");
    assert!(reason.contains("\"Site\""), "{reason}");
    let broken: Vec<_> = graph.broken().map(|l| l.from.as_str()).collect();
    assert_eq!(broken, vec!["old-link", "to-site"]);
}

#[test]
fn a_master_link_shows_once_per_instance_from_the_instance() {
    let graph = flow_graph(&document(), None);
    let instance = link(&graph, "cta", InteractionTrigger::Tap);
    assert_eq!(instance.page_id, SITE_PAGE);
    assert_eq!(instance.anchor, "cta");
    assert_eq!(instance.target_id.as_deref(), Some("pricing"));
    assert!(!instance.in_master);
    // The master itself resolves against every page and is not broken.
    let master = link(&graph, "btn", InteractionTrigger::Tap);
    assert_eq!(master.page_id, KIT_PAGE);
    assert!(master.in_master);
    assert!(master.broken.is_none());
    assert_eq!(master.target_page_id.as_deref(), Some(SITE_PAGE));
}

#[test]
fn a_master_scroll_target_follows_into_the_instance() {
    let graph = flow_graph(&document(), Some(SITE_PAGE));
    let icon = link(&graph, "cta/btn-icon", InteractionTrigger::Tap);
    assert_eq!(icon.anchor, "cta__btn-icon");
    assert_eq!(icon.action, FlowAction::ScrollTo);
    assert_eq!(icon.target_id.as_deref(), Some("cta__btn-label"));
    assert_eq!(icon.to.as_deref(), Some("cta/btn-label"));
    assert_eq!(icon.via.as_deref(), Some("instance cta (Button)"));
    assert!(icon.broken.is_none());
    let jump = link(&graph, "jump", InteractionTrigger::Tap);
    assert_eq!(jump.target_id.as_deref(), Some("sec"));
    assert_eq!(jump.from_name, "See features");
}

#[test]
fn a_node_filter_keeps_links_from_inside_and_into_the_node() {
    let mut graph = flow_graph(&document(), None);
    graph.retain_node("home");
    assert!(graph.links.iter().all(|l| l.page_id == SITE_PAGE));
    assert!(graph.links.iter().any(|l| l.from == "cta/btn-icon"));
    let mut graph = flow_graph(&document(), None);
    graph.retain_node("pricing");
    let froms: Vec<_> = graph.links.iter().map(|l| l.from.as_str()).collect();
    assert!(
        froms.contains(&"hero-link") && froms.contains(&"cta"),
        "{froms:?}"
    );
    let mut graph = flow_graph(&document(), None);
    graph.retain_node("cta/btn-icon");
    assert_eq!(graph.links.len(), 1);
}

#[test]
fn a_hidden_node_is_still_listed() {
    let mut doc = document();
    let pages = doc.pages.as_mut().expect("pages");
    let home = &mut pages[0].children[0];
    let child =
        crate::walkers::find_node_mut(std::slice::from_mut(home), &crate::NodeId::new("old-link"))
            .expect("old-link");
    child.base_mut().visible = Some(false);
    let graph = flow_graph(&doc, None);
    assert!(link(&graph, "old-link", InteractionTrigger::Tap).hidden);
}

/// The links of the chosen boards are the links of all of them.
fn assert_no_board_is_missed(doc: &PenDocument, label: &str) -> usize {
    let pages = pages_of(doc);
    let routes: Vec<_> = pages
        .iter()
        .map(|page| PageRoutes::of(page.roots))
        .collect();
    let mut all = Vec::new();
    for (index, page) in pages.iter().enumerate() {
        let boards: Vec<_> = page.roots.iter().collect();
        all.extend(links_of(doc, &pages, &routes, index, &boards));
    }
    assert_eq!(flow_graph(doc, None).links, all, "{label}");
    all.len()
}

#[test]
fn a_repeated_id_reads_as_the_node_that_comes_first() {
    let mut doc = document();
    let pages = doc.pages.as_mut().expect("pages");
    // The copies come after (page 1) and before (page 0) the originals.
    let mut instance = crate::walkers::find_node(&pages[0].children, &crate::NodeId::new("cta"))
        .expect("cta")
        .clone();
    pages[1].children.push(instance.clone());
    let mut frame = crate::test_support::frame("cta-2", "Plain", 0.0, 0.0, 9.0, 9.0, Vec::new());
    pages[1].children.push(frame.clone());
    instance.base_mut().id = "cta-2".into();
    pages[1].children.push(instance.clone());
    instance.base_mut().id = "cta-3".into();
    pages[1].children.push(instance);
    frame.base_mut().id = "cta-3".into();
    pages[1].children.push(frame);

    assert_no_board_is_missed(&doc, "repeated ids");
    // Only an id whose first node is an instance reads as one.
    let graph = flow_graph(&doc, Some(APP_PAGE));
    let icon = link(&graph, "cta-2__btn-icon", InteractionTrigger::Tap);
    assert_eq!(icon.via, None);
    let icon = link(&graph, "cta-3/btn-icon", InteractionTrigger::Tap);
    assert_eq!(icon.via.as_deref(), Some("instance cta-3 (Button)"));
}

/// Small documents of frames, instances of anything (each other included),
/// overrides and handlers, on up to three pages.
fn random_document(seed: u64) -> PenDocument {
    use serde_json::{json, Value};
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut below = move |count: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % count as u64) as usize
    };
    fn random_node(below: &mut dyn FnMut(usize) -> usize, depth: usize, next: &mut usize) -> Value {
        *next += 1;
        let id = format!("n{next}");
        let other = |below: &mut dyn FnMut(usize) -> usize| format!("n{}", below(30) + 1);
        let events = json!({"onTap": [{"scroll_to": {"target": other(below)}}, {"push": "/a"}]});
        let mut node = match below(5) {
            0 => json!({"type": "text", "content": "T"}),
            1 | 2 => {
                let mut node = json!({"type": "ref", "ref": other(below)});
                let key = other(below);
                match below(7) {
                    0 => node["descendants"] = json!({key: {"events": events}}),
                    1 => node["descendants"] = json!({key: {"name": "renamed"}}),
                    2 => node["descendants"] = json!({key: {"type": "ref", "ref": other(below)}}),
                    3 => node["children"] = json!([random_node(below, 0, next)]),
                    _ => {}
                }
                node
            }
            _ => {
                let count = if depth == 0 { 0 } else { below(4) };
                let children: Vec<Value> = (0..count)
                    .map(|_| random_node(below, depth - 1, next))
                    .collect();
                json!({"type": "frame", "width": 9, "height": 9, "children": children,
                       "reusable": below(3) == 0})
            }
        };
        node["id"] = json!(if below(20) == 0 { other(below) } else { id });
        if below(9) == 0 {
            node["events"] = events;
        }
        node
    }
    let mut next = 0;
    let pages: Vec<Value> = (0..1 + below(3))
        .map(|page| {
            let count = below(6);
            let children: Vec<Value> = (0..count)
                .map(|_| random_node(&mut below, 2, &mut next))
                .collect();
            json!({"id": format!("p{page}"), "name": "P", "children": children})
        })
        .collect();
    serde_json::from_value(json!({"version": "1.0.0", "children": [], "pages": pages}))
        .expect("document")
}

#[test]
fn no_board_with_a_link_is_left_out() {
    let links: usize = (1..=1500)
        .map(|seed| assert_no_board_is_missed(&random_document(seed), &format!("seed {seed}")))
        .sum();
    assert!(links > 1000, "{links}");
}

#[test]
fn a_document_without_handlers_has_screens_and_no_links() {
    fn strip(nodes: &mut [PenNode]) {
        for node in nodes {
            let mut value = serde_json::to_value(&*node).expect("node");
            let map = value.as_object_mut().expect("object");
            map.remove("events");
            map.remove("descendants");
            *node = serde_json::from_value(value).expect("node");
            if let Some(children) = node.children_mut() {
                strip(children);
            }
        }
    }
    let mut doc = document();
    for page in doc.pages.as_mut().expect("pages") {
        strip(&mut page.children);
    }
    for page in doc.pages.iter().flatten() {
        assert!(linking_boards(&doc, &page.children).is_empty());
    }
    let graph = flow_graph(&doc, None);
    assert!(graph.links.is_empty());
    assert_eq!(graph.screens, flow_graph(&document(), None).screens);

    // A handler that only an instance override writes still counts.
    let pages = doc.pages.as_mut().expect("pages");
    let cta = crate::walkers::find_node_mut(&mut pages[0].children, &crate::NodeId::new("cta"));
    let Some(PenNode::Ref(cta)) = cta else {
        panic!("cta is an instance");
    };
    cta.descendants = Some(BTreeMap::from([(
        "btn-label".to_owned(),
        serde_json::json!({"events": {"onTap": [{"pop": null}]}}),
    )]));
    assert!(!flow_graph(&doc, None).links.is_empty());
}
