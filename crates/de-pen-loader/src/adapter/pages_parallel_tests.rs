//! A page laid out on several threads equals the page laid out on one.

use super::*;
use de_editor_core::pen_node_ext::PenNodeExt;

/// `boards` flex boards with wrapping text, nested rows and fit-content
/// boxes the repair pass touches.
fn page(boards: usize) -> Vec<PenNode> {
    let board = |b: usize| {
        let rows: Vec<_> = (0..12)
            .map(|r| {
                serde_json::json!({
                    "type": "frame", "id": format!("b{b}r{r}"), "layout": "horizontal", "gap": r,
                    "width": "fill_container", "children": [
                        {"type": "rectangle", "id": format!("b{b}r{r}-i"), "width": 8 + r, "height": 9},
                        {"type": "frame", "id": format!("b{b}r{r}-f"), "layout": "vertical", "children": [
                            {"type": "text", "id": format!("b{b}r{r}-t"), "fontSize": 10 + r % 5,
                             "content": format!("Row {r} of board {b} with some words to wrap"),
                             "width": 60 + b % 40, "textGrowth": "fixed-width"},
                            {"type": "text", "id": format!("b{b}r{r}-u"), "content": "below"}]}]})
            })
            .collect();
        serde_json::from_value(serde_json::json!({
            "type": "frame", "id": format!("b{b}"), "x": b * 300, "y": b % 7, "width": 280,
            "layout": "vertical", "gap": 4, "padding": 8, "children": rows
        }))
        .expect("board")
    };
    (0..boards).map(board).collect()
}

fn payloads(roots: &[PenNode]) -> String {
    format!("{:?}", build_page("p", "P", roots, 0).children)
}

fn on_one_thread(roots: &[PenNode]) -> String {
    let mut children = lay_out_together(roots);
    mark_root_frame_clips(roots, &mut children);
    format!("{children:?}")
}

#[test]
fn threads_give_the_same_boxes() {
    let mut roots = page(40);
    assert!(lays_out_apart(&roots));
    assert_eq!(payloads(&roots), on_one_thread(&roots));

    // One id on two boards: their boxes depend on the order.
    let twin = roots[3].children().expect("rows")[2].clone();
    roots[30].children_mut().expect("rows").push(twin);
    assert!(!lays_out_apart(&roots));
    assert_eq!(payloads(&roots), on_one_thread(&roots));
}

#[test]
fn a_small_page_starts_no_threads() {
    assert!(!lays_out_apart(&page(4)));
    assert!(!lays_out_apart(&page(1)));
}
