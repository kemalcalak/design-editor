//! Layout / sizing / typography writers behind the PropertyPanel's
//! button groups.
//!
//! These used to live as byte-identical `impl WidgetHost*` blocks in
//! `de-host-native/src/widget_host/property_layout_dispatch.rs` and its
//! `de-host-web` twin. They are pure `EditorState` mutations keyed off
//! the widget-facade value enums, so they belong here — the hosts keep
//! only the layout-scene-dependent size resolution.

use de_editor_core::host_press_transitions::with_doc_history;
use de_editor_core::{EditorState, PropertyFocus};
use jian_ops_schema::node::{PenNode, ScriptNode, TextGrowth};
use jian_ops_schema::sizing::{SizingBehavior, SizingKeyword};

use crate::widgets::property_panel::{
    LayoutAlignValue, LayoutJustifyValue, TextAlignValue, TextGrowthValue, TextVerticalAlignValue,
};
use crate::widgets::property_panel_action::SizingMode;

/// Write the flex-layout mode onto the selected node.
pub fn set_selected_layout_mode(state: &mut EditorState, mode: de_editor_core::FlexLayout) {
    let id = state.selection.anchor.clone();
    if !id.is_real() {
        return;
    }
    let value = match mode {
        de_editor_core::FlexLayout::Free => "none",
        de_editor_core::FlexLayout::Vertical => "vertical",
        de_editor_core::FlexLayout::Horizontal => "horizontal",
        de_editor_core::FlexLayout::Grid => "grid",
    };
    state.commit_history();
    let _ = state.apply(de_editor_core::EditorCommand::SetNodeLayoutProp {
        node_id: id,
        property: "layout".to_string(),
        value: de_editor_core::LayoutPropValue::Keyword(value.to_string()),
    });
}

/// The Auto layout section's direction segments and Wrap checkbox.
pub fn apply_auto_layout_action(
    state: &mut EditorState,
    action: &crate::widgets::property_panel::PropertyPanelAction,
) {
    use crate::widgets::property_panel::PropertyPanelAction as A;
    match action {
        A::SetFlexLayout(mode) => set_selected_layout_mode(state, *mode),
        A::ToggleLayoutWrap => toggle_selected_wrap(state),
        _ => {}
    }
}

/// Flip `wrap` on the selected container (#379).
pub fn toggle_selected_wrap(state: &mut EditorState) {
    let id = state.selection.anchor.clone();
    if !id.is_real() {
        return;
    }
    let wraps = match state.selected_node() {
        Some(PenNode::Frame(n)) | Some(PenNode::Script(ScriptNode { frame: n, .. })) => {
            n.container.wrap == Some(true)
        }
        Some(PenNode::Group(n)) => n.container.wrap == Some(true),
        Some(PenNode::Rectangle(n)) => n.container.wrap == Some(true),
        _ => return,
    };
    state.commit_history();
    let _ = state.apply(de_editor_core::EditorCommand::SetNodeLayoutProp {
        node_id: id,
        property: "wrap".to_string(),
        value: de_editor_core::LayoutPropValue::Bool(!wraps),
    });
}

/// How `node` takes one side of its size, as the layout engine reads it. A
/// size nobody wrote is not a fixed one: a container then wraps its children
/// and a text its words, and an auto-width text ignores its numbers.
pub(crate) fn sizing_mode_of(node: &PenNode, width: bool) -> SizingMode {
    let ignores_numbers =
        matches!(node, PenNode::Text(text) if text.text_growth == Some(TextGrowth::Auto));
    match selected_sizing(node, width) {
        Some(SizingBehavior::Keyword(SizingKeyword::FillContainer)) => SizingMode::Fill,
        Some(SizingBehavior::Keyword(SizingKeyword::FitContent)) => SizingMode::Hug,
        Some(_) if !ignores_numbers => SizingMode::Fixed,
        _ => match node {
            PenNode::Frame(_)
            | PenNode::Script(_)
            | PenNode::Group(_)
            | PenNode::Boolean(_)
            | PenNode::Text(_) => SizingMode::Hug,
            PenNode::Rectangle(n) if n.children.as_ref().is_some_and(|c| !c.is_empty()) => {
                SizingMode::Hug
            }
            _ => SizingMode::Fixed,
        },
    }
}

/// Whether `width` / `height` of this node can be set to a mode. Every kind
/// the layout engine sizes takes the keywords; a group that only wraps its
/// layers has no side of its own to set.
pub(crate) fn takes_sizing_modes(node: &PenNode) -> bool {
    match node {
        PenNode::Group(_) | PenNode::Boolean(_) => !de_editor_core::is_sized_by_layers(node),
        PenNode::Line(_)
        | PenNode::Ref(_)
        | PenNode::Note(_)
        | PenNode::Context(_)
        | PenNode::Prompt(_)
        | PenNode::Browser(_) => false,
        _ => true,
    }
}

/// Give one side of the selected node `mode`. Fixed freezes the size it has
/// on the canvas now: `resolved` (`(width, height)`, read off the layout
/// scene BEFORE any instance-write redirect), or the node's own bounds,
/// which a keyword can leave much smaller. The mode it already has, one its
/// kind does not take, or a side with no size on the canvas to freeze
/// changes nothing and leaves no undo step.
pub fn set_selected_sizing(
    state: &mut EditorState,
    width: bool,
    mode: SizingMode,
    resolved: Option<(f64, f64)>,
) {
    let Some(node) = state.selected_node() else {
        return;
    };
    let authored = matches!(
        selected_sizing(node, width),
        Some(SizingBehavior::Number(_))
    );
    let unchanged = sizing_mode_of(node, width) == mode && (mode != SizingMode::Fixed || authored);
    if unchanged || !takes_sizing_modes(node) {
        return;
    }
    let bounds = de_editor_core::aggregate_bounds(node);
    let (w, h) = resolved.unwrap_or((bounds.w, bounds.h));
    if mode == SizingMode::Fixed && (if width { w } else { h }) <= 0.0 {
        return;
    }
    let growth = match node {
        PenNode::Text(text) => Some(text.text_growth.clone()),
        _ => None,
    };
    with_doc_history(state, |state| {
        let mut wrote = match mode.keyword() {
            None => {
                let (focus, size) = if width {
                    (PropertyFocus::SizeW, w)
                } else {
                    (PropertyFocus::SizeH, h)
                };
                state.commit_property_edit(focus, size.max(0.0) as f32)
            }
            Some(keyword) => set_sizing_keyword(state, width, &keyword),
        };
        if let Some(growth) = growth {
            wrote |= follow_text_growth(state, width, mode, growth, w);
        }
        wrote
    });
}

/// A text's growth has to allow the size it was just given: `auto` ignores
/// numbers, and a fixed height never wraps, so it is not one that hugs.
fn follow_text_growth(
    state: &mut EditorState,
    width: bool,
    mode: SizingMode,
    growth: Option<TextGrowth>,
    resolved_w: f64,
) -> bool {
    match (width, mode, growth) {
        // The width is pinned with it, at what it was on the canvas.
        (false, SizingMode::Fixed, Some(TextGrowth::Auto)) => {
            state.commit_property_edit(PropertyFocus::SizeW, resolved_w.max(0.0) as f32);
            set_layout_keyword(state, "textGrowth", "fixed-width-height")
        }
        // The height goes on hugging, whatever number it still carries.
        (true, SizingMode::Fixed, Some(TextGrowth::Auto)) => {
            set_sizing_keyword(state, false, &SizingKeyword::FitContent)
        }
        (false, SizingMode::Hug, Some(TextGrowth::FixedWidthHeight)) => {
            set_layout_keyword(state, "textGrowth", "fixed-width")
        }
        (true, SizingMode::Hug, Some(TextGrowth::FixedWidth)) => {
            set_layout_keyword(state, "textGrowth", "auto")
        }
        _ => false,
    }
}

fn set_sizing_keyword(state: &mut EditorState, width: bool, keyword: &SizingKeyword) -> bool {
    let value = match keyword {
        SizingKeyword::FitContent => "fit_content",
        SizingKeyword::FillContainer => "fill_container",
    };
    set_layout_keyword(state, if width { "width" } else { "height" }, value)
}

/// Flip `clipContent` on the selected container.
pub fn toggle_selected_clip_content(state: &mut EditorState) {
    let id = state.selection.anchor.clone();
    if !id.is_real() {
        return;
    }
    let current = state
        .selected_node()
        .map(selected_clip_content)
        .unwrap_or(false);
    state.commit_history();
    let _ = state.apply(de_editor_core::EditorCommand::SetNodeLayoutProp {
        node_id: id,
        property: "clipContent".to_string(),
        value: de_editor_core::LayoutPropValue::Bool(!current),
    });
}

pub fn set_selected_text_align(state: &mut EditorState, value: TextAlignValue) {
    let keyword = match value {
        TextAlignValue::Left => "left",
        TextAlignValue::Center => "center",
        TextAlignValue::Right => "right",
        TextAlignValue::Justify => "justify",
    };
    set_selected_layout_keyword(state, "textAlign", keyword);
}

pub fn set_selected_layout_align(state: &mut EditorState, value: LayoutAlignValue) {
    let keyword = match value {
        LayoutAlignValue::Start => "start",
        LayoutAlignValue::Center => "center",
        LayoutAlignValue::End => "end",
    };
    set_selected_layout_keyword(state, "alignItems", keyword);
}

pub fn set_selected_layout_justify(state: &mut EditorState, value: LayoutJustifyValue) {
    let keyword = match value {
        LayoutJustifyValue::Start => "start",
        LayoutJustifyValue::Center => "center",
        LayoutJustifyValue::End => "end",
        LayoutJustifyValue::SpaceBetween => "space_between",
        LayoutJustifyValue::SpaceAround => "space_around",
    };
    set_selected_layout_keyword(state, "justifyContent", keyword);
}

pub fn set_selected_text_vertical_align(state: &mut EditorState, value: TextVerticalAlignValue) {
    let keyword = match value {
        TextVerticalAlignValue::Top => "top",
        TextVerticalAlignValue::Middle => "middle",
        TextVerticalAlignValue::Bottom => "bottom",
    };
    set_selected_layout_keyword(state, "textAlignVertical", keyword);
}

pub fn set_selected_text_growth(state: &mut EditorState, value: TextGrowthValue) {
    let keyword = match value {
        TextGrowthValue::Auto => "auto",
        TextGrowthValue::FixedWidth => "fixed-width",
        TextGrowthValue::FixedWidthHeight => "fixed-width-height",
    };
    set_selected_layout_keyword(state, "textGrowth", keyword);
}

/// Commit a family picked in the font dropdown. A blank family is
/// dropped so the picker can't clear the authored `fontFamily`.
pub fn set_selected_text_font_family(state: &mut EditorState, family: &str) {
    if family.trim().is_empty() {
        return;
    }
    set_selected_layout_keyword(state, "fontFamily", family);
}

/// Commit a named-weight choice from the typography weight dropdown.
pub fn set_selected_font_weight(state: &mut EditorState, weight: u16) {
    let id = state.selection.anchor.clone();
    if !id.is_real() {
        return;
    }
    state.commit_history();
    let _ = state.commit_property_edit(PropertyFocus::FontWeight, weight as f32);
}

fn set_selected_layout_keyword(state: &mut EditorState, property: &str, keyword: &str) {
    if !state.selection.anchor.is_real() {
        return;
    }
    state.commit_history();
    set_layout_keyword(state, property, keyword);
}

/// Write one keyword property on the anchor; the caller owns the undo step.
fn set_layout_keyword(state: &mut EditorState, property: &str, keyword: &str) -> bool {
    let node_id = state.selection.anchor.clone();
    node_id.is_real()
        && state.apply(de_editor_core::EditorCommand::SetNodeLayoutProp {
            node_id,
            property: property.to_string(),
            value: de_editor_core::LayoutPropValue::Keyword(keyword.to_string()),
        })
}

fn selected_sizing(node: &PenNode, width: bool) -> Option<&SizingBehavior> {
    match (node, width) {
        (PenNode::Frame(n) | PenNode::Script(ScriptNode { frame: n, .. }), true) => {
            n.container.width.as_ref()
        }
        (PenNode::Frame(n) | PenNode::Script(ScriptNode { frame: n, .. }), false) => {
            n.container.height.as_ref()
        }
        (
            PenNode::Group(n)
            | PenNode::Boolean(jian_ops_schema::node::BooleanNode { group: n, .. }),
            true,
        ) => n.container.width.as_ref(),
        (
            PenNode::Group(n)
            | PenNode::Boolean(jian_ops_schema::node::BooleanNode { group: n, .. }),
            false,
        ) => n.container.height.as_ref(),
        (PenNode::Rectangle(n), true) => n.container.width.as_ref(),
        (PenNode::Rectangle(n), false) => n.container.height.as_ref(),
        (PenNode::Ellipse(n), true) => n.width.as_ref(),
        (PenNode::Ellipse(n), false) => n.height.as_ref(),
        (PenNode::Polygon(n), true) => n.width.as_ref(),
        (PenNode::Polygon(n), false) => n.height.as_ref(),
        (PenNode::Path(n), true) => n.width.as_ref(),
        (PenNode::Path(n), false) => n.height.as_ref(),
        (PenNode::Text(n), true) => n.width.as_ref(),
        (PenNode::Text(n), false) => n.height.as_ref(),
        (PenNode::TextInput(n), true) => n.width.as_ref(),
        (PenNode::TextInput(n), false) => n.height.as_ref(),
        (PenNode::Image(n), true) => n.width.as_ref(),
        (PenNode::Image(n), false) => n.height.as_ref(),
        (PenNode::IconFont(n), true) => n.width.as_ref(),
        (PenNode::IconFont(n), false) => n.height.as_ref(),
        (PenNode::TextArea(n), true) => n.width.as_ref(),
        (PenNode::TextArea(n), false) => n.height.as_ref(),
        (PenNode::Select(n), true) => n.width.as_ref(),
        (PenNode::Select(n), false) => n.height.as_ref(),
        (PenNode::Switch(n), true) => n.width.as_ref(),
        (PenNode::Switch(n), false) => n.height.as_ref(),
        (PenNode::Checkbox(n), true) => n.width.as_ref(),
        (PenNode::Checkbox(n), false) => n.height.as_ref(),
        (PenNode::Slider(n), true) => n.width.as_ref(),
        (PenNode::Slider(n), false) => n.height.as_ref(),
        (PenNode::RadioGroup(n), true) => n.width.as_ref(),
        (PenNode::RadioGroup(n), false) => n.height.as_ref(),
        (PenNode::NumberInput(n), true) => n.width.as_ref(),
        (PenNode::NumberInput(n), false) => n.height.as_ref(),
        (PenNode::Progress(n), true) => n.width.as_ref(),
        (PenNode::Progress(n), false) => n.height.as_ref(),
        (PenNode::Tabs(n), true) => n.width.as_ref(),
        (PenNode::Tabs(n), false) => n.height.as_ref(),
        (PenNode::Note(n) | PenNode::Context(n) | PenNode::Prompt(n), true) => n.width.as_ref(),
        (PenNode::Note(n) | PenNode::Context(n) | PenNode::Prompt(n), false) => n.height.as_ref(),
        (PenNode::Browser(n), true) => n.width.as_ref(),
        (PenNode::Browser(n), false) => n.height.as_ref(),
        (PenNode::Line(_) | PenNode::Ref(_), _) => None,
    }
}

fn selected_clip_content(node: &PenNode) -> bool {
    match node {
        PenNode::Frame(n) | PenNode::Script(ScriptNode { frame: n, .. }) => {
            n.container.clip_content.unwrap_or(false)
        }
        PenNode::Group(n)
        | PenNode::Boolean(jian_ops_schema::node::BooleanNode { group: n, .. }) => {
            n.container.clip_content.unwrap_or(false)
        }
        PenNode::Rectangle(n) => n.container.clip_content.unwrap_or(false),
        _ => false,
    }
}
