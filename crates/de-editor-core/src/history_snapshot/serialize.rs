//! A snapshot written as the document it holds, without materializing it.

use super::SharedDoc;
use jian_ops_schema::node::PenNode;
use jian_ops_schema::page::PenPage;
use jian_ops_schema::PenDocument;
use serde::ser::{SerializeMap, SerializeSeq};
use serde::{Serialize, Serializer};
use std::sync::Arc;

/// Serialize the shared snapshot directly as the canonical `PenDocument`
/// wire shape. This lets background saves keep unchanged top-level subtrees
/// behind `Arc` instead of materializing a second owned document first.
impl Serialize for SharedDoc {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // No `..`: a new document field fails to compile here until it is
        // written below, or every desktop save would drop it (#513).
        let PenDocument {
            version,
            name,
            themes,
            variables,
            pages,
            children: _,
            format_version,
            responsive,
            id,
            app,
            routes,
            state,
            lifecycle,
            logic_modules,
            design_md,
            conversion,
            motion,
        } = &self.skeleton;
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("version", version)?;
        serialize_option(&mut map, "name", name)?;
        serialize_option(&mut map, "themes", themes)?;
        serialize_option(&mut map, "variables", variables)?;
        if pages.is_some() {
            map.serialize_entry("pages", &SharedPages(self))?;
        }
        map.serialize_entry("children", &SharedNodes(&self.root_children))?;
        serialize_option(&mut map, "formatVersion", format_version)?;
        serialize_option(&mut map, "responsive", responsive)?;
        serialize_option(&mut map, "id", id)?;
        serialize_option(&mut map, "app", app)?;
        serialize_option(&mut map, "routes", routes)?;
        serialize_option(&mut map, "state", state)?;
        serialize_option(&mut map, "lifecycle", lifecycle)?;
        serialize_option(&mut map, "logicModules", logic_modules)?;
        serialize_option(&mut map, "designMd", design_md)?;
        serialize_option(&mut map, "conversion", conversion)?;
        serialize_option(&mut map, "motion", motion)?;
        map.end()
    }
}

fn serialize_option<M, T>(map: &mut M, key: &'static str, value: &Option<T>) -> Result<(), M::Error>
where
    M: SerializeMap,
    T: Serialize,
{
    if let Some(value) = value {
        map.serialize_entry(key, value)?;
    }
    Ok(())
}

struct SharedNodes<'a>(&'a [Arc<PenNode>]);

impl Serialize for SharedNodes<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(self.0.len()))?;
        for node in self.0 {
            seq.serialize_element(node.as_ref())?;
        }
        seq.end()
    }
}

struct SharedPages<'a>(&'a SharedDoc);

impl Serialize for SharedPages<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let pages = self.0.skeleton.pages.as_deref().unwrap_or_default();
        let mut seq = serializer.serialize_seq(Some(pages.len()))?;
        for (index, page) in pages.iter().enumerate() {
            let children = self
                .0
                .page_children
                .get(index)
                .map(Vec::as_slice)
                .unwrap_or_default();
            seq.serialize_element(&SharedPage { page, children })?;
        }
        seq.end()
    }
}

struct SharedPage<'a> {
    page: &'a PenPage,
    children: &'a [Arc<PenNode>],
}

impl Serialize for SharedPage<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // No `..`, for the same reason as the document's.
        let PenPage {
            id,
            name,
            children: _,
            background_color,
            state,
            lifecycle,
        } = self.page;
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("id", id)?;
        map.serialize_entry("name", name)?;
        map.serialize_entry("children", &SharedNodes(self.children))?;
        serialize_option(&mut map, "backgroundColor", background_color)?;
        serialize_option(&mut map, "state", state)?;
        serialize_option(&mut map, "lifecycle", lifecycle)?;
        map.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapshot_writes_every_field_of_the_document() {
        let source = serde_json::json!({
            "version": "1.0.0",
            "name": "Doc",
            "themes": {"mode": ["light", "dark"]},
            "variables": {"ink": {"type": "color", "value": "#111111"}},
            "pages": [{
                "id": "p1",
                "name": "Page 1",
                "children": [{"type": "rectangle", "id": "r1"}],
                "backgroundColor": "#eeeeee"
            }],
            "children": [],
            "formatVersion": "1.0",
            "responsive": true,
            "id": "doc-1",
            "motion": "reduced"
        });
        let doc: PenDocument = serde_json::from_value(source).expect("document");
        let written = serde_json::to_value(SharedDoc::capture(&doc, None)).expect("snapshot");
        assert_eq!(written["motion"], "reduced");
        assert_eq!(written, serde_json::to_value(&doc).expect("document"));
    }
}
