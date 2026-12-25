//! The glyph before each row of the command palette (#402), and the split of
//! a chord into its keys.

use de_editor_core::command_palette::{PaletteCommand, PaletteItem};
use de_editor_core::Tool;

use crate::widgets::home_surface::HomeGlyph;
use crate::widgets::icons::Icon;
use crate::widgets::toolbar::icon_for_tool;

pub(crate) fn row_glyph(item: &PaletteItem) -> HomeGlyph {
    HomeGlyph::Shared(match item {
        PaletteItem::Command(command) => return command_glyph(*command),
        PaletteItem::Page(_) => return HomeGlyph::File,
        PaletteItem::RecentFile(_) => Icon::FileText,
        PaletteItem::Component(_) => Icon::Component,
        PaletteItem::Variable(_) => Icon::SlidersHorizontal,
        PaletteItem::AskAgent(_) => Icon::MessageCircle,
        PaletteItem::Layer(found) => match found.kind {
            "text" => Icon::Type,
            "ref" => Icon::Component,
            "image" => Icon::Image,
            "ellipse" => Icon::Circle,
            "polygon" => Icon::Triangle,
            "line" => Icon::Minus,
            "path" => Icon::PenTool,
            "frame" => Icon::Frame,
            _ => Icon::Square,
        },
    })
}

fn command_glyph(command: PaletteCommand) -> HomeGlyph {
    use PaletteCommand as C;
    HomeGlyph::Shared(match command {
        C::FindLayers => Icon::Search,
        C::Undo => Icon::Undo,
        C::Redo => Icon::Redo,
        C::Duplicate => Icon::Copy,
        C::Delete => Icon::Trash,
        C::SelectAll => Icon::SelectionPointer,
        C::Group => Icon::Frame,
        C::Ungroup => Icon::Unlink,
        C::CreateComponent | C::ComponentBrowser => Icon::Component,
        C::CombineVariants => Icon::LayoutGrid,
        C::RenameLayers => Icon::Pencil,
        C::BooleanUnion => Icon::SquaresUnite,
        C::BooleanSubtract => Icon::SquaresSubtract,
        C::BooleanIntersect => Icon::SquaresIntersect,
        C::BooleanExclude => Icon::SquaresExclude,
        C::Flatten => Icon::PenTool,
        C::OutlineStroke => Icon::Circle,
        C::FlipHorizontal => Icon::FlipHorizontal,
        C::FlipVertical => Icon::FlipVertical,
        C::BringForward => Icon::ArrowUp,
        C::SendBackward => Icon::ArrowDown,
        C::ToolSelect => icon_for_tool(Tool::Select),
        C::ToolFrame => icon_for_tool(Tool::Frame),
        C::ToolRectangle => icon_for_tool(Tool::Rect),
        C::ToolEllipse => icon_for_tool(Tool::Ellipse),
        C::ToolLine => icon_for_tool(Tool::Line),
        C::ToolPolygon => icon_for_tool(Tool::Polygon),
        C::ToolStar => icon_for_tool(Tool::Star),
        C::ToolPen => icon_for_tool(Tool::Pen),
        C::ToolPencil => icon_for_tool(Tool::Pencil),
        C::ToolText => icon_for_tool(Tool::Text),
        C::ToolNote => icon_for_tool(Tool::Note),
        C::ToolHand => icon_for_tool(Tool::Hand),
        C::ToolBrowser => icon_for_tool(Tool::Browser),
        C::InsertImage => Icon::Image,
        C::InsertIcon => Icon::Sparkles,
        C::Preview => Icon::Play,
        C::Present => return HomeGlyph::Presentation,
        C::FitAll => Icon::Maximize,
        C::TogglePanel => Icon::PanelLeft,
        C::ToggleCodePanel => Icon::Code,
        C::ToggleVariables => Icon::SlidersHorizontal,
        C::ToggleDesignMd => Icon::BookOpen,
        C::TogglePrototypeLinks => Icon::ArrowUpRight,
        C::TogglePixelGridSnap => Icon::LayoutGrid,
        C::ImportFigma | C::ImportHtml => Icon::Upload,
        C::Settings => Icon::Settings,
        C::NewChat => Icon::MessageCircle,
        C::GitPanel => Icon::GitBranch,
        C::NewFile => Icon::FilePlus,
        C::OpenFile => Icon::FolderOpen,
        C::Save | C::SaveAs => Icon::Save,
        C::ExportImage => Icon::Download,
    })
}

/// The keys of a chord, in order: `⌘⇧Z` reads ⌘, ⇧, Z and `Ctrl+Shift+Z`
/// reads Ctrl, Shift, Z.
pub(crate) fn chord_keys(chord: &str) -> impl Iterator<Item = &str> + Clone {
    let mut rest = chord;
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        let end = if matches!(first, '⌘' | '⌥' | '⇧' | '⌃') {
            first.len_utf8()
        } else {
            // A key named by the separator itself ("+") is a key.
            rest.char_indices()
                .skip(1)
                .find(|(_, c)| *c == '+')
                .map_or(rest.len(), |(at, _)| at)
        };
        let (key, tail) = rest.split_at(end);
        rest = match tail.strip_prefix('+') {
            Some(next) if !next.is_empty() => next,
            _ => tail,
        };
        Some(key)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chord_splits_into_its_keys() {
        let keys = |chord: &'static str| chord_keys(chord).collect::<Vec<_>>();
        assert_eq!(keys("⌘⇧Z"), ["⌘", "⇧", "Z"]);
        assert_eq!(keys("⌘↵"), ["⌘", "↵"]);
        assert_eq!(keys("⌫"), ["⌫"]);
        assert_eq!(keys("Ctrl+Shift+Z"), ["Ctrl", "Shift", "Z"]);
        assert_eq!(keys("Ctrl++"), ["Ctrl", "+"]);
        assert_eq!(keys("Delete"), ["Delete"]);
        assert!(keys("").is_empty());
        for command in PaletteCommand::ALL {
            let spec = command.spec();
            for (chord, joint) in [(spec.mac, ""), (spec.other, "+")] {
                assert_eq!(keys(chord).join(joint), chord);
            }
        }
    }
}
