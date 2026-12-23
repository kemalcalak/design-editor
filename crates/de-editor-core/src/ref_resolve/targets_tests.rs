use super::super::resolve_nodes;
use super::*;
use crate::ref_resolve::resolve_refs_for_canvas_roots;

/// Nested instances, a repeated id, a cycle, an unknown target and an
/// override that swaps in a component no `ref` node names.
fn doc() -> PenDocument {
    jian_ops_schema::load_str(
        r##"{"version":"1.0.0","pages":[
          {"id":"p0","name":"One","children":[
            {"type":"frame","id":"plain","width":9,"height":9,
             "children":[{"type":"rectangle","id":"plain-leaf","width":1,"height":1}]},
            {"type":"frame","id":"board","width":99,"height":99,"children":[
              {"type":"rectangle","id":"leaf","width":1,"height":1},
              {"type":"ref","id":"one","ref":"outer"},
              {"type":"frame","id":"row","children":[
                {"type":"ref","id":"gone","ref":"missing"},
                {"type":"ref","id":"loop","ref":"cycle"},
                {"type":"ref","id":"swap","ref":"outer","descendants":{
                  "outer-leaf":{"type":"ref","id":"outer-leaf","ref":"swapped"}}}]}]},
            {"type":"ref","id":"root-ref","ref":"inner"},
            {"type":"ref","id":"root-gone","ref":"missing"}]},
          {"id":"p1","name":"Two","children":[
            {"type":"frame","id":"outer","reusable":true,"width":50,"height":20,"children":[
              {"type":"rectangle","id":"outer-leaf","width":2,"height":2},
              {"type":"ref","id":"nested","ref":"inner"}]},
            {"type":"frame","id":"inner","reusable":true,"width":8,"height":8,
             "children":[{"type":"rectangle","id":"inner-leaf","width":3,"height":3}]},
            {"type":"frame","id":"inner","reusable":true,"width":77,"height":77},
            {"type":"frame","id":"cycle","reusable":true,"width":8,"height":8,
             "children":[{"type":"ref","id":"again","ref":"cycle"}]},
            {"type":"frame","id":"swapped","reusable":true,"width":6,"height":6}]}
        ],"children":[]}"##,
    )
    .expect("fixture parses")
    .value
}

fn roots(doc: &PenDocument) -> &[PenNode] {
    &doc.pages.as_ref().expect("pages")[0].children
}

#[test]
fn targeted_lookups_expand_like_the_document_index() {
    let doc = doc();
    let indexed = NodeLookup::from_document(&doc);
    let want = resolve_nodes(roots(&doc), &indexed, &mut BTreeSet::new());
    assert_eq!(resolve_refs_for_canvas_roots(roots(&doc), &doc), want);

    let expander = RefExpander::new(roots(&doc), &doc);
    let one_by_one: Vec<PenNode> = roots(&doc)
        .iter()
        .flat_map(|root| expander.expand(root))
        .collect();
    assert_eq!(one_by_one, want);
    let text = serde_json::to_string(&want).expect("serializes");
    for id in [
        "one__nested__inner-leaf",
        "root-ref__inner-leaf",
        "plain-leaf",
    ] {
        assert!(text.contains(&format!("\"{id}\"")), "{id} in {text}");
    }
    assert!(!text.contains("\"gone\"") && !text.contains("root-gone"));
}

#[test]
fn an_expander_names_every_component_it_used() {
    let doc = doc();
    let expander = RefExpander::new(roots(&doc), &doc);
    assert!(expander.looked_up().is_empty());
    for root in roots(&doc) {
        expander.expand(root);
    }
    let looked_up = expander.looked_up();
    let ids: Vec<&str> = looked_up.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["cycle", "inner", "missing", "outer", "swapped"]);
    for (id, node) in &looked_up {
        assert_eq!(node.is_none(), id == "missing");
    }
    // The first of two nodes with one id wins, as in the index.
    let inner = looked_up[1].1.expect("inner");
    assert!(inner.children().is_some());
}

#[test]
fn first_nodes_finds_pages_before_the_root_list() {
    let mut doc = doc();
    doc.children = vec![roots(&doc)[0].clone()];
    let ids = HashSet::from(["plain-leaf", "swapped", "nowhere"]);
    let found = first_nodes(&doc, &ids);
    assert_eq!(found.len(), 2);
    let page_leaf = &roots(&doc)[0].children().expect("children")[0];
    assert!(std::ptr::eq(found["plain-leaf"], page_leaf));
    assert!(first_nodes(&doc, &HashSet::new()).is_empty());
}
