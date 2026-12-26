//! `PropertyPanelAction` — the button / checkbox / dropdown actions
//! the property panel emits. Split out of `property_panel.rs` to
//! keep that file under the 800-line ceiling; re-exported from
//! `property_panel` so `widgets::PropertyPanelAction` is unchanged.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlignValue {
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextVerticalAlignValue {
    Top,
    Middle,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextGrowthValue {
    Auto,
    FixedWidth,
    FixedWidthHeight,
}

// The font-family catalogue (bundled + system enumeration + search
// filter) lives in `property_panel_typography.rs`; the picker emits
// `SetFontFamilyIndex` into its visible-entries list.

/// Named font-weight options for the typography weight dropdown — a
/// port of the TS `WEIGHT_OPTIONS` (thin … black).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontWeightChoice {
    Thin,
    ExtraLight,
    Light,
    Regular,
    Medium,
    Semibold,
    Bold,
    ExtraBold,
    Black,
}

impl FontWeightChoice {
    pub const ALL: [Self; 9] = [
        Self::Thin,
        Self::ExtraLight,
        Self::Light,
        Self::Regular,
        Self::Medium,
        Self::Semibold,
        Self::Bold,
        Self::ExtraBold,
        Self::Black,
    ];

    /// Numeric weight written to the node.
    pub fn value(self) -> u16 {
        match self {
            Self::Thin => 100,
            Self::ExtraLight => 200,
            Self::Light => 300,
            Self::Regular => 400,
            Self::Medium => 500,
            Self::Semibold => 600,
            Self::Bold => 700,
            Self::ExtraBold => 800,
            Self::Black => 900,
        }
    }

    /// The bare numeric weight string (`"100"` … `"900"`) for the
    /// dropdown's "number + name" rows.
    pub fn numeric_label(self) -> &'static str {
        match self {
            Self::Thin => "100",
            Self::ExtraLight => "200",
            Self::Light => "300",
            Self::Regular => "400",
            Self::Medium => "500",
            Self::Semibold => "600",
            Self::Bold => "700",
            Self::ExtraBold => "800",
            Self::Black => "900",
        }
    }

    /// i18n key for the named label (`text.weight.*`).
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Thin => "text.weight.thin",
            Self::ExtraLight => "text.weight.extralight",
            Self::Light => "text.weight.light",
            Self::Regular => "text.weight.regular",
            Self::Medium => "text.weight.medium",
            Self::Semibold => "text.weight.semibold",
            Self::Bold => "text.weight.bold",
            Self::ExtraBold => "text.weight.extrabold",
            Self::Black => "text.weight.black",
        }
    }

    /// The named choice nearest to a numeric weight — used to show the
    /// node's current weight in the dropdown trigger.
    pub fn nearest(weight: u16) -> Self {
        Self::ALL
            .into_iter()
            .min_by_key(|c| (c.value() as i32 - weight as i32).abs())
            .unwrap_or(Self::Regular)
    }
}

/// How one side of a node's box is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SizingMode {
    /// A number.
    #[default]
    Fixed,
    /// Takes the room its container has.
    Fill,
    /// Wraps its content.
    Hug,
}

impl SizingMode {
    pub const ALL: [Self; 3] = [Self::Fixed, Self::Fill, Self::Hug];

    /// The schema keyword; a fixed side has none.
    pub fn keyword(self) -> Option<jian_ops_schema::sizing::SizingKeyword> {
        use jian_ops_schema::sizing::SizingKeyword as K;
        match self {
            Self::Fixed => None,
            Self::Fill => Some(K::FillContainer),
            Self::Hug => Some(K::FitContent),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutAlignValue {
    Start,
    Center,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutJustifyValue {
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
}

/// Which compositing dropdown owns the shared picker state. Kept in
/// editor-core because the open / hover state persists across the
/// immutable panel snapshot rebuilt each frame.
pub type CompositingTarget = de_editor_core::CompositingPickerTarget;

/// Actions the Code panel emits. SelectFramework + Copy mutate state
/// directly; Generate/Regenerate/Cancel raise pending flags the host
/// codegen session (P3) drains; Download/ExportBundle are host file IO.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CodegenAction {
    SelectFramework(de_editor_core::codegen::Framework),
    Generate,
    Regenerate,
    Cancel,
    Copy,
    Download,
    ExportBundle,
    /// Scroll the framework tab strip one step left (left chevron).
    ScrollFrameworksLeft,
    /// Scroll the framework tab strip one step right (right chevron).
    ScrollFrameworksRight,
    /// A Design-view Code chip (#30): pick the framework and open the
    /// Code view.
    OpenInCodeView(de_editor_core::codegen::Framework),
}

/// Button / checkbox actions in the property panel that don't
/// map to a text input. The host dispatches these in `apply_press`
/// after the text-input hit-test misses.
///
/// `PartialEq` only (not `Eq`) — `AdjustEffectParam` carries an `f32`.
/// No longer `Copy` — `SetInteractionNavigate` carries a `String`
/// (an owned route path); every call site now clones or moves rather
/// than relying on an implicit bitwise copy.
#[derive(Debug, Clone, PartialEq)]
pub enum PropertyPanelAction {
    /// Switch `editor_ui.property_tab` — the Code view header's close
    /// button returns to Design.
    SetPropertyTab(de_editor_core::PropertyTab),
    SetFlexLayout(de_editor_core::FlexLayout),
    /// Auto layout Wrap checkbox (horizontal layout, #379).
    ToggleLayoutWrap,
    ToggleCornerExpand,
    /// Corner smoothing slider press / drag step, in percent (#389).
    SetCornerSmoothing(f32),
    SetFillRule(jian_ops_schema::node::path::PathFillRule),
    /// Open or close one of the Layer / Fill compositing dropdowns.
    ToggleCompositingPicker(CompositingTarget),
    /// Set the selected node's subtree blend mode. `None` is the
    /// canonical source-over / Normal default.
    SetNodeBlendMode(Option<jian_ops_schema::style::BlendMode>),
    /// Set the selected node's canonical sibling-mask semantics.
    /// `None` means the node is not a mask.
    SetNodeMaskType(Option<jian_ops_schema::node::base::MaskType>),
    /// Set one authored fill layer's blend mode. `None` is Normal.
    SetFillBlendMode {
        index: usize,
        mode: Option<jian_ops_schema::style::BlendMode>,
    },
    /// Pick how the width (`width: true`) or the height is set, from the
    /// mode menu inside that size field (#402).
    SetSizing {
        width: bool,
        mode: SizingMode,
    },
    /// Lock or unlock the selected node.
    ToggleNodeLock,
    /// Show or hide Appearance's blend, mask and smoothing rows.
    ToggleAppearanceMore,
    /// Give a node without a stroke one, or take its stroke away.
    AddStroke,
    RemoveStroke,
    /// Show or hide the Code section's framework chips.
    ToggleCodeSection,
    ToggleSizeClipContent,
    SetLayoutAlign(LayoutAlignValue),
    SetLayoutJustify(LayoutJustifyValue),
    SetLayoutAlignment {
        justify: LayoutJustifyValue,
        align: LayoutAlignValue,
    },
    /// User clicked the header "Create Component" affordance.
    CreateComponent,
    /// User clicked "Detach component" on a reusable component —
    /// host sheds the `reusable` flag (TS `detachComponent` case 1).
    DetachComponent,
    /// User clicked "Go to component" on an instance — host selects
    /// the master component node.
    GoToComponent,
    /// User clicked "Detach instance" — host materializes the Ref
    /// into an independent subtree (TS `detachComponent` case 2).
    DetachInstance,
    /// Reset the selected instance descendant to its master node (#166):
    /// drops its `descendants` override.
    ResetInstanceOverride,
    /// Open or close the selected Ref's component-target list.
    ToggleInstanceComponentPicker,
    /// Retarget the selected canonical Ref to another registered
    /// component id. The host writes this into the existing `ref`
    /// field; no extra persisted instance schema is involved.
    SetInstanceComponent(String),
    /// Flip boolean property `index` of the selected instance (#367).
    ToggleInstanceProp(usize),
    /// Show the next preferred component in instance property `index`.
    CycleInstanceProp(usize),
    /// Remove property `index` of the selected master.
    RemoveComponentProperty(usize),
    /// Make this field of the selected node (inside a master) a new
    /// property of the master.
    BindComponentProperty(crate::widgets::property_panel_component_props::BindOffer),
    /// A variant row's action (#368).
    Variant(crate::widgets::property_panel_variants::VariantAction),
    /// A slot row's action (#376).
    Slot(crate::widgets::property_panel_slots::SlotAction),
    /// User clicked fill `index`'s `⋯` button — toggles its menu
    /// (`editor_ui.fill_menu_open`).
    ToggleFillMenu(usize),
    /// User clicked fill `index`'s fill-type dropdown — host toggles
    /// the picker open for that fill (`fill_type_picker` + the index
    /// it targets).
    ToggleFillTypePicker(usize),
    /// User picked a fill type from the dropdown for fill `index`.
    SetFillType {
        index: usize,
        fill_type: de_editor_core::FillType,
    },
    /// User clicked the Fill section header "+" — appends a new fill.
    AddFill,
    /// User clicked fill `index`'s row remove button — removes that
    /// fill.
    RemoveFill(usize),
    /// User moved one fill layer to an adjacent final index.
    MoveFill {
        from: usize,
        to: usize,
    },
    /// User clicked the gradient-stops header "+".
    AddGradientStop,
    /// User clicked a gradient stop row remove button.
    RemoveGradientStop(usize),
    /// User clicked a colour swatch (Fill or Stroke section). Host
    /// opens the floating colour picker tied to that target.
    OpenColorPicker(de_editor_core::ColorTarget),
    /// User clicked the colour swatch on fill `index`'s Solid body row.
    /// Host opens the HSV picker bound to that fill via
    /// `open_color_picker_for_fill`. A separate variant from
    /// `OpenColorPicker(ColorTarget::Fill)` so the fill index rides
    /// along without widening the shared `ColorTarget` enum (which
    /// would ripple across the colour-variable / HSV systems).
    OpenFillColorPicker(usize),
    /// User clicked the `{}` affordance beside a fill/stroke colour
    /// row. Host toggles the colour-variable picker for that target.
    ToggleColorVariablePicker(de_editor_core::ColorTarget),
    /// User picked a colour variable row from the inline picker.
    BindColorVariable {
        target: de_editor_core::ColorTarget,
        index: usize,
    },
    /// User clicked the current variable binding row to resolve it
    /// back into a concrete colour.
    UnbindColorVariable(de_editor_core::ColorTarget),
    /// User clicked the Export section's scale dropdown — host
    /// toggles `editor_ui.export_scale_picker_open` (the inline
    /// 1x/2x/3x select popup). Does NOT open the Export modal —
    /// that is reached only via File ▸ Export Image (⇧⌘P).
    ToggleExportScalePicker,
    /// User clicked the Export header's "+" / "−" — expands or
    /// collapses the section (`editor_ui.export_section_open`).
    ToggleExportSection,
    /// User clicked the Export section's format dropdown — host
    /// toggles `editor_ui.export_format_picker_open` (the inline
    /// select popup listing every `ExportFormat`).
    ToggleExportFormatPicker,
    /// User picked a scale (1.0 / 2.0 / 3.0) from the inline popup.
    SetExportScale(f32),
    /// User picked a format from the inline popup.
    SetExportFormat(de_editor_core::ExportFormat),
    /// User clicked the Export section's Export button — host queues
    /// `FileAction::ExportImageConfirm` so the document exports at
    /// the chosen scale + format (pops the native Save dialog).
    ExportImageNow,
    /// User clicked the Effects section's "+" — host toggles the
    /// effect-kind add-menu.
    ToggleEffectAddPicker,
    /// User picked an effect kind in the add-menu.
    AddEffect(crate::widgets::property_panel_snapshot::EffectKind),
    /// User clicked an effect row's eye affordance.
    SetEffectVisible(usize, bool),
    /// User clicked the "✕" on an effect row — host removes the
    /// effect at this index from the selected node.
    RemoveEffect(usize),
    /// User clicked a "−" / "+" stepper on an effect parameter row.
    /// `new_value` is the post-step value (the walker computed it
    /// from the current value ± the step); the host writes it via
    /// `EditorCommand::SetEffectParam`.
    AdjustEffectParam {
        effect: usize,
        field: de_editor_core::EffectField,
        new_value: f32,
    },
    /// User clicked an effect parameter's value — host focuses it
    /// for keyboard entry (`editor_ui.effect_param_focus`). `value`
    /// is the current committed value, used to seed the draft.
    FocusEffectParam {
        effect: usize,
        field: de_editor_core::EffectField,
        value: f32,
    },
    /// User clicked the colour swatch on a Shadow effect's colour
    /// row — host opens the HSV picker bound to
    /// `effect[index].color`.
    OpenEffectColorPicker(usize),
    /// User clicked the `图片` fill body row — host opens an image
    /// fill popover, matching the TS right-panel image editor.
    ToggleImageFillPopover,
    /// User clicked the popover close button.
    CloseImageFillPopover,
    /// User picked a fill/fit/crop/tile mode in the image-fill
    /// popover.
    SetImageFillMode(de_editor_core::ImageFillMode),
    /// User clicked the image-fill popover's upload well — host opens
    /// a file picker and writes the chosen file into the selected
    /// node's primary fill as `PenFill::Image { url: <data-url> }`.
    PickFillImage,
    /// User clicked one of the image adjustment tracks.
    SetImageAdjustment {
        field: de_editor_core::ImageAdjustmentField,
        value: f32,
    },
    /// User clicked the image adjustment reset affordance.
    ResetImageAdjustments,
    /// User clicked the image popover's "match image ratio" row — host
    /// keeps the node's width and writes the height that reproduces the
    /// image's own proportions. Only emitted while the intrinsic source
    /// size is actually known (see
    /// `property_panel_image_ratio::image_source_size`), so the host can
    /// treat it as a request it is expected to be able to satisfy.
    MatchImageAspectRatio,
    /// Clear the active page's authored canvas background so the
    /// editor theme surface is used again.
    ClearPageBackground,
    /// User clicked the Icon section's icon/library row — host opens
    /// the native Lucide picker in replace-selection mode.
    OpenSelectedIconPicker,
    SetTextAlign(TextAlignValue),
    SetTextVerticalAlign(TextVerticalAlignValue),
    SetTextGrowth(TextGrowthValue),
    ToggleFontFamilyPicker,
    /// User clicked a row in the font-family picker. The index is
    /// into `property_panel_typography::font_picker_entries(...)`
    /// built from the SAME (imported list, system list, search)
    /// inputs — the host re-derives the list to resolve the family
    /// string.
    SetFontFamilyIndex(usize),
    /// User clicked the picker's bottom "Import font…" row — host
    /// opens a native font-file dialog (desktop) and registers the
    /// chosen file. No-op on web until Phase 4 wires a file input.
    ImportFont,
    /// User clicked the inline remove-x on an imported font entry.
    /// The index is into the SAME `font_picker_entries(...)` list —
    /// the host resolves the family and drops it from the registry +
    /// disk store. No-op on web until Phase 4.
    RemoveImportedFont(usize),
    /// User clicked the image section's Search button — host toggles
    /// `editor_ui.image_panel.search_open` (and seeds the query from
    /// `imageSearchQuery ?? name`, TS `initialQuery`).
    ToggleImageSearchPopover,
    /// User clicked the image section's Generate button.
    ToggleImageGeneratePopover,
    /// User submitted the search popover's query (Enter or the
    /// search icon-button).
    RunImageSearch,
    /// User clicked a result cell — host writes its thumb URL into
    /// the selected image node's `src` (TS `onSelect(thumbUrl)`).
    SelectImageSearchResult(usize),
    /// User clicked Generate in the generate popover's idle view.
    RunImageGenerate,
    /// User clicked Apply on the generated preview — host writes the
    /// preview URL into the node's `src` and closes the popover.
    ApplyGeneratedImage,
    /// User clicked Retry on the preview — back to the idle view.
    RetryImageGenerate,
    /// User clicked "Open Settings" in the not-configured view —
    /// host opens the settings modal on the Images tab.
    OpenImageGenSettings,
    /// User clicked Relink on the local-asset warning row — host
    /// pops a file dialog and rewrites the image node's `src`.
    RelinkImage,
    /// Add default video metadata to the selected image node.
    AddVideo,
    /// Remove video metadata from the selected image node.
    RemoveVideo,
    /// Toggle the selected image node's video autoplay policy.
    ToggleVideoAutoplay,
    /// Toggle the selected image node's video loop policy.
    ToggleVideoLoop,
    /// Toggle the selected image node's video muted policy.
    ToggleVideoMuted,
    /// Toggle whether the selected image node's video holds its last frame.
    ToggleVideoHoldLastFrame,
    /// Toggle click-to-replay handling for the selected image node's video.
    ToggleVideoClickToReplay,
    /// User clicked the typography weight dropdown — host toggles
    /// `editor_ui.font_weight_picker_open`.
    ToggleFontWeightPicker,
    /// User picked a named weight from the dropdown.
    SetFontWeight(FontWeightChoice),
    /// User clicked the Auto layout header's alignment button — host
    /// toggles `editor_ui.layout_align_popover_open`.
    ToggleLayoutAlignPopover,
    /// User clicked the stroke-section gear — host toggles
    /// `editor_ui.stroke_mode_popover_open`.
    ToggleStrokeModePopover,
    /// User picked a stroke edit mode in the gear popover — host pins
    /// `editor_ui.stroke_edit_mode` + reshapes side widths.
    SetStrokeMode(de_editor_core::PaddingEditMode),
    /// User picked Inside / Center / Outside in the Stroke section's
    /// alignment row.
    SetStrokeAlign(jian_ops_schema::style::StrokeAlign),
    /// User picked a cell in the Stroke section's Cap / Join / Dash rows.
    SetStrokeStyle(de_editor_core::fills::StrokeStyleEdit),
    /// User clicked a flip button in the Position header — toggles the
    /// mirror flag on every selected node.
    FlipSelection(de_editor_core::FlipAxis),
    /// User clicked a path operation button in the Position header
    /// (#388): host-owned, the geometry needs skia.
    PathOperation(de_editor_core::path_ops::PathOperation),
    /// User picked a cell of the Scale section's anchor grid (#394).
    SetScaleAnchor(de_editor_core::ScaleAnchor),
    /// User picked a preset in a primary shader fill's preset row.
    SetShaderPreset(de_editor_core::ShaderPreset),
    /// User clicked the preset row's "Custom" cell: restore the custom
    /// program a preset pick replaced (#141).
    RestoreCustomShader,
    /// User clicked a Rows / Columns `−` / `+` in a primary mesh
    /// gradient's body (#142).
    EditMeshLattice(de_editor_core::MeshLatticeEdit),
    /// User pressed or dragged a ranged-float uniform slider of a
    /// shader fill / effect (#164): write `value` to row `index`. The
    /// first step of a drag snapshots history.
    DragShaderUniform {
        target: de_editor_core::ShaderTarget,
        index: usize,
        value: f32,
    },
    /// User clicked a boolean shader uniform's checkbox (#165): write
    /// `on` to row `index`, one undo step.
    ToggleShaderUniform {
        target: de_editor_core::ShaderTarget,
        index: usize,
        on: bool,
    },
    /// User clicked a shader body's Code button: open the source
    /// editor on that program (#164).
    OpenShaderSource(de_editor_core::ShaderTarget),
    /// User clicked the Widget section's `checked` toggle on a Switch
    /// / Checkbox node — host flips the literal `checked` bool to
    /// `new_value`.
    ToggleWidgetChecked(bool),
    /// Turn the selected annotation into a note, context or prompt (#12).
    SetAnnotationKind(jian_ops_schema::node::AnnotationKind),
    /// Flip / step the selected script's boolean / enum input at this
    /// index, or open its source in the code editor (#19).
    ToggleScriptInput(usize),
    CycleScriptInput(usize),
    OpenScriptSource,
    /// Switch the selected browser node to a device preset (#20).
    SetBrowserDevice(&'static str),
    /// Render the selected browser's page again (#20).
    ReloadBrowser,
    /// Let an opened document's held pages load (#20).
    AllowBrowserPages,
    /// User clicked an Interactions row, the Interactions header "+" or
    /// a Motion row's property dropdown — host toggles the shared
    /// popover for that target (`editor_ui.interaction_menu_*`).
    ToggleInteractionMenu(de_editor_core::interaction_edit::InteractionMenuTarget),
    /// User picked a trigger in the "+" popover — the popover switches
    /// to that trigger's actions; nothing is written yet.
    PickInteractionTrigger(de_editor_core::interaction_edit::InteractionTrigger),
    /// User picked "Navigate to <path>" for `trigger`.
    SetInteractionNavigate {
        trigger: de_editor_core::interaction_edit::InteractionTrigger,
        path: String,
    },
    /// User picked "Back (pop)" for the trigger.
    SetInteractionPop(de_editor_core::interaction_edit::InteractionTrigger),
    /// User picked "Scroll to <section>" for `trigger` (#176).
    SetInteractionScrollTo {
        trigger: de_editor_core::interaction_edit::InteractionTrigger,
        target: String,
    },
    /// User picked "Open URL" for the trigger; the URL row edits it.
    SetInteractionOpenUrl(de_editor_core::interaction_edit::InteractionTrigger),
    /// User picked "Change to <trigger>": the actions move to `to`.
    MoveInteraction {
        from: de_editor_core::interaction_edit::InteractionTrigger,
        to: de_editor_core::interaction_edit::InteractionTrigger,
    },
    /// User picked Slide (`push`) or Fade (`replace`) under a navigate.
    SetInteractionTransition {
        trigger: de_editor_core::interaction_edit::InteractionTrigger,
        verb: de_editor_core::interaction_edit::NavigateVerb,
    },
    /// User picked "Remove" in the popover, or a multi-action trigger's
    /// "Remove all" — host clears that trigger's handler (and the whole
    /// `events` field when nothing else is left in it).
    RemoveInteraction(de_editor_core::interaction_edit::InteractionTrigger),
    /// The jump button beside a trigger's row (#371): select and frame
    /// the screen or section its action leads to.
    GoToInteractionTarget(de_editor_core::interaction_edit::InteractionTrigger),
    /// "Open overlay…" / "Swap overlay…" in a trigger's popover (#372):
    /// the popover switches to the frames the overlay can show.
    PickOverlayTarget {
        trigger: de_editor_core::interaction_edit::InteractionTrigger,
        swap: bool,
    },
    /// A frame picked for `trigger`'s overlay: `open_overlay`, or
    /// `swap_overlay` when `swap`.
    SetInteractionOverlay {
        trigger: de_editor_core::interaction_edit::InteractionTrigger,
        target: String,
        swap: bool,
    },
    /// "Close overlay" for the trigger.
    SetInteractionCloseOverlay(de_editor_core::interaction_edit::InteractionTrigger),
    /// One option of `trigger`'s overlay: position grid, close-outside
    /// checkbox, background, animation, direction.
    SetOverlayOption {
        trigger: de_editor_core::interaction_edit::InteractionTrigger,
        edit: de_editor_core::overlay_edit::OverlayOptionEdit,
    },
    /// A top-level frame's Mark as screen / Set as start screen / Remove
    /// screen row (#223).
    EditScreenMarker(de_editor_core::screen_marker_edit::ScreenMarkerEdit),
    /// Motion header "+": append a fade-in animation.
    AddAnimation,
    /// A Motion row's remove button.
    RemoveAnimation(usize),
    /// A Motion row's On load | In view cell.
    SetAnimationTrigger {
        index: usize,
        trigger: jian_ops_schema::motion::MotionTrigger,
    },
    /// User picked a property in a Motion row's dropdown.
    SetAnimationProperty {
        index: usize,
        property: de_editor_core::motion_edit::MotionProperty,
    },
    /// "Transition" in the Interactions "+": give the node the default
    /// node-level `transition` (#176).
    AddTransition,
    /// The Transition row's remove button.
    RemoveTransition,
    /// User picked an easing in the Transition row's dropdown.
    SetTransitionEasing(de_editor_core::transition_edit::MotionEasing),
    /// Code panel action — see `CodegenAction`.
    Codegen(CodegenAction),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codegen_action_wraps_into_property_action() {
        use de_editor_core::codegen::Framework;
        let a = PropertyPanelAction::Codegen(CodegenAction::SelectFramework(Framework::Vue));
        assert_eq!(
            a,
            PropertyPanelAction::Codegen(CodegenAction::SelectFramework(Framework::Vue))
        );
        // distinct variants are not equal
        assert_ne!(
            PropertyPanelAction::Codegen(CodegenAction::Generate),
            PropertyPanelAction::Codegen(CodegenAction::Copy)
        );
    }
}
