# Rust Shell

Desktop editor chrome implemented in Rust against jian-skia. This is the **canonical** Design Editor implementation — the original TypeScript editor (`apps/web`, `apps/desktop`, `apps/cli`, `pen-*`) has been **retired**, so the Rust shell is the product, not a parity port. `// ported from pen-*` comments below name the retired TS as historical origin; that code lives only in git history now.

## Crate layout

> **The browser editor is removed (#401).** `de-host-web` (the CanvasKit wasm
> host), `de-host-web-server` and the `--serve-web` daemon with its `web_*`
> routes are gone, together with the wasm bundle, its asset pipeline and the
> runtime catalog / asset fetch features. Sections below still describe some
> behaviour as "both hosts", "native and web" or "CanvasKit"; read those as
> history — only the native (desktop) half exists. `de-editor-core` and
> `de-editor-ui` stay wasm32-clean for now (whether to keep that rule and the
> `RenderBackend` seam is a separate decision).
>
> **Phase 7.3 reorg — read before trusting paths below.** The old
> `design-editor-shell-*` crates were dissolved/renamed; deeper sections in this doc
> may still cite pre-reorg paths. Map them: `design-editor-shell-native` →
> **`de-host-native`**, `design-editor-shell-web` → **`de-host-web`**,
> `design-editor` → **`de-host-desktop`**. `design-editor-shell-core` was
> **split**, not just renamed: widgets / Document / `RenderBackend` →
> **`de-editor-ui`**, the MCP wire layer → **`de-mcp`** (flat `de-mcp/src/*.rs`,
> no `mcp/` subdir). The `wasm-libc-shim` + `vendor/skia-safe-op` wasm-skia fork
> are **retired**.
>
> **2026-07 dedupe + split campaign (`839f474a..d2d8104c`) — second stale-path
> layer.** Three structural changes ripple through the sections below. (1) The
> canonical editor state is `EditorState` in **`de-editor-core/src/state.rs`**;
> there is no `document/` directory in any crate, so every `shell-core/src/document/*.rs`
> path in the "Document model", pen-tool, colour-picker, and hot-path sections
> names a file that no longer exists — the behaviour they describe is still
> accurate, the paths are not. (2) The native↔web `widget_host` fork is
> **single-sourced** — see "Shared host logic" below for where the real logic
> lives. (3) The 800-line cap now holds **workspace-wide with zero violations**,
> so nearly every module named below is a spine plus sibling files; a path that
> resolves to a directory instead of a single file is the split, not a rename.

```
crates/
├── de-editor-ui/         Platform-free widgets + RenderBackend facade (wasm32-clean); re-exports the render scene from jian-scene + scene_vars from de-editor-core
├── de-editor-core/       Canonical `.de` (PenDocument) editor state + EditorCommand + scene_vars (design-variable resolution)
├── de-editor-host-core/  Transport-free host state machines shared by all hosts
├── de-host-native/       Native host lib: WidgetHostNative + skia-safe GL backend (desktop)
├── de-host-desktop/      Desktop binary `design-editor` (winit + skia-safe GL); also `--mcp` / `--mcp-http`
├── de-cli/               `de` command-line tool
├── de-util/              Dependency-free leaf: hex-colour / JSON / XML helpers
└── …                     de-mcp / de-ai / de-ai-skills / de-codegen / de-orchestrator / de-figma /
                          de-git / de-opmerge / de-pen-loader / de-design-lint / de-config-store /
                          de-process-io / de-acp / de-i18n / de-rpc-transport / de-smoke /
                          de-host-services / de-html / de-pptx
```

`de-util` is the workspace's single source for three helpers that had drifted
into many copies: `hex_color` (nine divergent implementations, one of which
panicked on non-ASCII input), `json_escape` (one copy was lossy), and
`xml_escape` (one copy omitted the quote entity — an attribute-injection gap).
It must stay dependency-free and wasm32-clean: it sits in the build graph of
the wasm32-clean crates (de-editor-core / de-editor-ui, the Chrome extension
core). Reach for it instead of writing
a local `parse_hex` / `escape_json` again.

`vendor/jian/` is a submodule providing the rendering primitive layer (`jian-skia` Skia adapter, `jian-host-desktop` GL plumbing, `jian-core` event types + taffy layout, `jian-scene` canonical render scene — `LayoutScene` + hit-test + path geometry, consumed by OP and any jian app); `vendor/casement` is the winit fork; `vendor/agent` is the cross-product Rust agent runtime. All are referenced by path in the workspace Cargo.toml.

## Key invariants

- **de-host-native tests need `--features gl-host`.** `gl-host` is a non-default feature (keeps `skia-safe/gl` out of the raster build used by de-host-services), and the entire `widget_host` module is gated behind it — a default-feature `cargo test -p de-host-native` runs 55 tests instead of 676 and gives ZERO coverage of `widget_host/` changes. Always test native with `--features gl-host`.

- **de-editor-ui (widgets) stays wasm32-clean** (spec v19 §1.2). No skia-safe / winit / accesskit_winit. The `RenderBackend` trait is the only seam between widget code and platform.
- **Widget code lives in de-editor-ui only.** The host (de-host-native `widget_host.rs` + `widget_host/`) is a thin platform arm over it. `tools/check-widget-boundary.sh` keeps the primitive widget impls (`tree`, `prop_row`, `text_input`) in de-editor-ui.
- **Max 800 lines per file — zero violations workspace-wide.** As of `d2d8104c` no `.rs` file in `crates/` exceeds the cap, and the sibling-module split is the universal shape: a spine keeps the public surface and `mod` declarations, cohesive clusters move into siblings, and re-exports keep every import path and test name stable. Splits are pure code motion — when you split, do not also change behaviour. Test modules follow the same rule (`foo_tests.rs`, or a `foo/tests/` directory when the tests themselves outgrow the cap). Check with `find crates -name '*.rs' -exec wc -l {} + | awk '$1>800'`.
- **Every crate inherits the workspace lints.** Each `crates/*/Cargo.toml` ends with `[lints] workspace = true` (`tools/check-workspace-lints.sh`, run in CI); add it to a new crate. The root `[workspace.lints.clippy]` denies `unchecked_time_subtraction`, which catches `Instant - Duration` and `Duration - Duration`. On Windows an `Instant` counts from boot, so backdating underflows and panics on a freshly booted machine (#434); a negative `Duration` panics too. Use `checked_sub` / `saturating_sub`, or move the other side forward (`now + d`) / compare `elapsed()`.
- **Blocking on a future from sync host code goes through `de_host_services::chat_runtime::block_on_anywhere`.** A bare `Runtime::block_on` (or a privately-built current-thread runtime) aborts with "runtime within runtime" when the caller happens to sit on a tokio worker. `block_on_anywhere` picks the safe strategy for whichever context it is called from; it is the only sanctioned entry point and is exercised by tests for the no-runtime, multi-thread-worker, and borrowing-non-`Send`-future cases.
- **Fallible paths carry typed error enums, not `String`.** The whole workspace is converted (80+ enums; `Result<_, String>` survives at exactly two documented boundary sites). Find the domain's enum in its `*_error.rs` / `error.rs` sibling module (e.g. `CliError`, `ProgramError`, `McpServeError`, `ExportError`, `McpLiveError`, `DocIoError`, `ImageGenerateError`). The pattern to copy: one enum per failure domain in its own sibling module, structured fields instead of pre-formatted text, a `Display` impl that reproduces the previous message **byte-identically** (so user-visible strings and their tests don't move), and `From` impls that collapse the `map_err` adapters at the call sites. New fallible code should introduce or reuse an enum rather than add another `Result<_, String>`.
- **Product assets are embedded.** Prompt Center and Scene Template previews, the scene-template `.de` documents, the core icon catalog and the gzipped Material Symbols / phosphor catalogs (#4, inflated with `flate2` on first lookup) are `include_bytes!` / `include_str!` on every target; the simple-icons brand catalog is installed at startup via `set_brand_catalog` (`de_host_services::brand_catalog`). The browser-era runtime fetch (`web_assets`, `runtime-icon-catalog`, `runtime-locale-catalog`, `slim-corpus`) went with the web host (#401).

## Document model (`shell-core/src/document/`)

Single source of truth for editor state — mirrors TS `useCanvasStore` + `useDocumentStore` + `useAIStore` collapsed into one.

```text
Document
├── pages: Vec<Page>          (id + name + nodes)
├── active_page_index
├── selected: NodeId          (NONE = no selection)
├── tool: Tool                (Select / Rect / Ellipse / Polygon / Star / Line / Pen / Text / Frame / Hand)
├── viewport: Viewport        (pan_x / pan_y / zoom + zoom_at + pan)
├── chat: ChatState           (messages, input, focused, anchor, collapsed)
└── ui: UiState               (sidebar_open, layer_panel_width, property_panel_width,
                               property_focus, property_input: TextInputState,
                               settings_input: TextInputState,
                               agent_settings_open, agent_settings (focus, tab, connected[5],
                               mcp_server, mcp_cli_enabled[8], images_*, hover_provider),
                               color_picker, pen_in_progress, pen_cursor_doc,
                               pending_pen_history,
                               layer_context_menu, page_context_menu,
                               theme_mode, locale, locale_picker_open,
                               shape_picker_open, shape_tool,
                               flex_layout, size_fill_width / fill_height / hug_width /
                               hug_height / clip_content, fill_type, fill_type_picker_open,
                               property_tab (Design|Code))
```

Mutators on `Document`:

- `commit_property_edit(focus, value)` — write parsed f32 to position / size / rotation / stroke width.
- `set_selected_color(is_fill, color)` — write hex-parsed `Color` to fill or stroke.
- `set_selected_bounds(rect)` — handle-drag resize.
- `set_selected_rotation(radians)` — rotation-ring drag.
- `translate_selected(dx, dy)` — node-drag move (recurses into descendants when the matched node is bounded so children don't detach).
- `delete_selected()` — remove the selected node from its parent's children (Delete / Backspace shortcut).
- `duplicate_selected(&mut next_id, offset_doc_px)` — deep-clone with fresh ids; lifts the allocator past `max_node_id() + 1` (`checked_add` so `u64::MAX` returns None instead of colliding).
- `reorder_selected(ReorderDirection::Up | Down)` — swap with next/prev sibling (`[` / `]`).
- `deselect_all()` — clear selection (Escape last tier).
- `max_node_id()` — largest raw id across pages + children, for the duplicate allocator guard.
- `node_at_doc_point(p)` — top-most-first hit-test honoring per-node rotation.
- `start_pen_path` / `add_pen_point` / `finish_pen_path` (`document/pen.rs`) — multi-anchor `NodeKind::Path` builder; history snapshot captured BEFORE the first anchor so undo restores pre-pen state; finish strips 1-anchor (invisible) paths instead of polluting the undo stack.
- `group_selected` / `ungroup_selected` (`document/grouping.rs`) — Cmd+G / Cmd+Shift+G; group wraps selected siblings under a fresh `NodeKind::Group` whose `aggregate_bounds` covers the union.
- `add_page` / `duplicate_page` / `remove_page` / `rename_page_committed` (`document/page_mutators.rs`).
- `open_color_picker(target, click_y)` (`document/color_picker.rs`) — anchors a floating HSV picker; HSV stays anchored across the RGB-rounding cycle so dragging the hue slider doesn't visibly snap.

`Node.rotation: f32` (radians, cw +); paint applies `RenderBackend::rotate(radians, pivot)` around the node's centre. Bounded-Frame drag carries descendants — children's bounds are document-space-absolute. `Node.corner_radius: f32` (doc-px) is honored by Rect / Frame paint via `fill_round_rect` / `stroke_round_rect` when `radius * zoom > 0.5`; below that threshold paint collapses to `fill_rect` / `stroke_rect`.

`Node::aggregate_bounds` returns child-union bounds for container nodes (Group / unbounded Frame) so the property panel reports meaningful W/H.

`NodeKind` now spans Frame / Group / Rect / Ellipse / Polygon / Line / Text / Path / Other; each has its own canvas paint (oval, triangle polygon, diagonal line, fill+stroke rect, polyline through `node.points`, shaped text). The `RenderBackend` trait grew `fill_oval` / `stroke_oval` / `fill_polygon` / `stroke_polygon` / `rotate` / `fill_svg_path` so both native + web backends can paint them; `fill_svg_path` covers brand logos that ship as filled SVG paths in a non-24×24 viewBox.

`FillType { Solid, LinearGradient, RadialGradient, Image }` + `FlexLayout { Free, Vertical, Horizontal }` drive the property panel's dropdowns / button groups; both live on `Document.ui` so toggles persist across selection changes.

## Widgets (`shell-core/src/widgets/`)

| Widget            | Section                                                                                                                              | File                                                                                                                                    |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------- |
| FilePill / CanvasActions | Floating chrome over the canvas (#30, #402, no title bar), both 36 px in either density: file pill top-left (logo = Home · name = File menu, with an amber dot = Save while there are unsaved changes · page name = page list), action pill top-right, as wide as the inspector under it (plug = Agents & MCP with its status in the tooltip · `</>` Code view · Preview · Download · Export); one `ChromeHit` enum | `file_pill.rs`, `page_menu.rs`, `canvas_actions.rs`, `panel_toggle.rs`, `chrome_hit.rs`, `chrome_tooltip.rs`; window-control dots in `window_strip.rs` |
| Floating cards    | Editor v3 (#86): left card (Agent / Layers / Components / Images) and properties card over a full-bleed canvas, the panel motion (`panel_reveal`, 220 ms) and `paint_card` | `floating_panels.rs`; core motion in `editor_ui_state/panel_motion.rs` |
| LayerPanel        | Left rail — Pages + Layers sections                                                                                                  | `layer_panel.rs`                                                                                                                        |
| Toolbar           | The tool rail: panel toggle (while the left panel is shut) / Select / Frame / shapes slot / draw slot / Text / Image / Note / Hand / commands (⌘) | `toolbar.rs` |
| ShapePicker       | The menu of a rail slot (`ToolSlot`): Shapes = Rectangle / Ellipse / Polygon / Star / Line / Icon / Browser, Draw = Pen / Pencil (a star is a polygon with `innerRadius`, geometry in `de-editor-ui/src/polygon_geometry.rs`) | `shape_picker.rs` |
| CanvasViewport    | Center — node tree + grid + viewport transform                                                                                       | `canvas_viewport.rs`                                                                                                                    |
| PropertyPanel     | Right rail (272, Compact 232) — pinned header (selection glyph + name + kind, or the Code view with ✕, `property_panel_header.rs`) + sections + interactive inputs, grouped as Component / Properties / Slots / Position / Layout / the kind's own section / Appearance / Fill / Stroke / Effects / Interactions / Export / Code (#402) | `property_panel.rs` + the `property_panel_*.rs` family + `property_panel/`, `property_panel_snapshot/`, `property_panel_tests/` |
| AIChatPlaceholder | Floating — chat with drag + 4-corner snap + collapse pill                                                                            | `ai_chat_panel.rs`                                                                                                                      |
| LocalePicker      | File ▸ Language dropdown under the file pill (15 native names + Check)                                                               | `locale_picker.rs`                                                                                                                      |
| StatusBar         | Floating bottom-right — zoom controls                                                                                                | `status_bar.rs`                                                                                                                         |
| icons             | lucide d-string library (50+ icons; 24×24 viewBox stroke art)                                                                        | `icons.rs`                                                                                                                              |
| brand_icons       | Claude / OpenAI / Gemini / Copilot / Antigravity / Grok filled logos + OpenCode primitive logo                                      | `brand_icons.rs`                                                                                                                        |
| ColorPicker       | HSV overlay (Cmd-Shift-C or fill/stroke swatch click) — sat/value box + hue strip + hex input                                        | `color_picker.rs`                                                                                                                       |
| LayerContextMenu  | Right-click overlay on layer rows + page tabs (Rename / Duplicate / Delete / Group / Ungroup / Lock / Hide; subset on page tabs)     | `layer_context_menu.rs`                                                                                                                 |
| AgentSettings     | Cmd+, window — 900×700 (Comfortable 960×760), sidebar (General / Agents / MCP / Images / Fonts / Shortcuts, version and update state at the foot) + one scrolling page of titled rows | `agent_settings_panel.rs` + `agent_settings_{general,agents,mcp,mcp_servers,images,fonts,shortcuts}*.rs` |
| theme             | shadcn-dark palette tokens (incl. `canvas_surface`)                                                                                  | `theme.rs`                                                                                                                              |
| i18n              | 15 canonical locale catalogs, 2,175 direct keys each, sharded main → `_git` → `_panel` → `_collab` in the `de-i18n` crate                       | `de-i18n/src/i18n/{en,zh_cn,zh_tw,ja,ko,fr,es,de,pt,ru,hi,tr,th,vi,id}{,_git,_panel,_collab}.rs`                                                 |

## Theme + i18n

`Document.ui` carries chrome-level state including `theme_mode` (Dark/Light), `locale`, and `locale_picker_open`:

- `theme_for(ui)` returns the active `Theme` — since #30 Home's v2 tokens mapped onto the shadcn slots (`home_surface_palette::chrome_theme`), so the editor, Settings and the chat share one palette. Widget builders read it instead of hardcoding `Theme::dark()`, so flipping the theme (File menu footer) reflows the entire chrome. The chrome font is Manrope (`text_metrics::CHROME_FONT_FAMILY`), and every chrome run is painted and measured in it (#441); a surface that deliberately paints another face (a jian `Button` / `Select` / `TextInputView` in "Inter", a hex or code readout) names it by a constant and measures in that constant. `tools/check-text-measure.sh` fails the build on family-blind measurement, a `"system-ui"` literal or a string-literal family in a widget paint run or measurement; `widgets/chrome_family_paint_tests/` paints each surface into `FamilyGapBackend::chrome_strict` (the chrome face and every other named face measure differently in Latin, Cyrillic and CJK, a heavier weight is wider, and every measurement is recorded with its family and weight) and checks run family and weight == measured family and weight and that labels stay in their boxes in all 15 locales.
- **Label-sized chrome is measured, not estimated (#435, #440).** A control whose box is sized from its label (chips, footer / modal buttons, segmented controls, wrapped modal copy, the layer menu) writes its layout once against `widgets::label_widths::LabelWidths` and runs it in two modes: paint uses `LabelWidths::measuring(backend)` (a run not measured yet is measured through `text_metrics` in the family and weight it is painted in, and kept), every backend-less hit-test / hover / tooltip path uses `LabelWidths::cached()`. Widths live in one thread-local map keyed on (text, size, family, weight), so the locale and label set are part of the key and a kept run is never shaped again (two generations of 4096, so a rollover keeps what the last frames used). Wrapped copy goes through `LabelWidths::wrap` (Latin at spaces, CJK and Thai between clusters), which keeps the finished lines in a second map keyed on (text, width, size, family, weight); its per-prefix measurements are not kept, so a long CJK paragraph is one entry and a hover reads it back without wrapping again. The entry points are `measured_*` / `*_with` twins of the backend-less ones: `host_canvas_geometry::measured_chrome_layout` (file pill + canvas actions), `WhatsNewModal` / `UpdateModal::measured_rect`, `HomeSurface::measured_layout` / `measured_mcp_popover`, the settings panes' `api_layout_with` / `acp_layout_with` / `cli_layout_with`, the System row button, `measure_copy_chips` (MCP tab), and the Asset Center's tab track (`panel_controls::segment_width_for`, `tab_track_rect_with`). The cache falls back to an estimate only for a run nothing has measured yet. Tests paint into `FamilyGapBackend` and check each label against the box the cached hit-test resolves (`label_fit_test_support`). Label-sized action buttons (`chrome_buttons::fit_button_width`: choose file, Download, Dismiss, Rename layers Apply / Cancel, Replace all, the HTML-import diagnostics toggle) read `LabelWidths::cached()`, which their paint fills first with `measure_button_labels`. Since #451 the Prompt Center and Asset Center (filter / category / basis / import chips, labels, the paste box's wrap and caret), the chat's chip row, model chip, New button and minimized bar, the code-complete action chips and the slideshow counter are on it too (`*_with` twins: `filter_chip_rects_with`, `basis_chip_rect_with`, `chip_row_with`, `footer_layout_with`, `header_with`, `pill_rect_with`, …). `LabelWidths::fit` ellipsizes the same way: a label that fits comes back borrowed, a cut one is cut once and kept (`Fitted`), so a repaint neither measures nor allocates. A cut is found by binary search and kept per whole px of the box. The design.md body wraps at its painted widths (`design_md_wrap::wrap_md_runs`: words measured with `LabelWidths::unkept`, which keeps nothing, so a long brief never crowds chrome labels out of the cache; a word wider than the line broken by `LabelWidths::wrap`; code / colour runs kept whole with their chip / swatch widths; each run carries its advance, `PlacedRun`, so paint measures nothing), and `design_md_line_cache` keeps only a build a measuring pass made. The gallery panels' search / topic / save-title fields resolve press-to-caret and the IME caret from the widths their paint kept (`text_input_measured`, warmed by `paint_text_input_view`), and the Asset Center paste box wraps and places its caret per cluster (`line_break::clusters`). The slideshow counter is sized for its widest label (the total's digit count in the widest digit), so Next and Exit never move while stepping. jian's `Button` measures its label in its own "Inter" (kemalcalak/jian#31). Since #476 the left rail's tab row, the Git branch pill, the branch menu's footer actions and the Components tab (category pills, "Kit:" dropdown, Delete / Cancel) are on it too. The host resolves the tab row before it has a backend, so `SlidesPanelTabs::paint` lays the row out again from measured widths; the Components tab's paint calls `measure_labels` first (every category and both confirm labels, shown or not). `tools/check-text-measure.sh` (R4) rejects a new per-character width estimate in widget code; its `R4_ALLOWED` list names the monospace grids, and the estimates older than the rule that still have to move: the Code view's framework chips, the properties panel's code chips, the chat's tool source badge, the chat transcript's wrapping and selection offsets (`ai_chat_text_size::CHAR_UNIT_PX`), the Variables panel labels and the layer rows. An entry excuses one estimate, so a second one in the same file fails.
- `Document::t(key)` translates via `i18n::translate(self.ui.locale, key)`. Keys retain the retired TS app's dot.case convention (`common.untitled`, `pages.title`, `layers.title`, `ai.newChat`, `ai.tipSelectElements`, `layout.flexLayout`, `fill.title`, `stroke.title`, `effects.title`, `export.title`, `property.createComponent`, `topbar.agentsAndMcp`), but the Rust tables are now the canonical source.
- 15 supported locales (matches TS dropdown order): EnUs / ZhCn / ZhTw / Ja / Ko / Fr / Es / De / Pt / Ru / Hi / Tr / Th / Vi / Id. Each carries a `display_name()` (English / 简体中文 / 繁體中文 / 日本語 / 한국어 / Français / Español / Deutsch / Português / Русский / हिन्दी / Türkçe / ไทย / Tiếng Việt / Bahasa Indonesia).
- File ▸ Language (the menu's footer globe) opens a `LocalePicker` dropdown under the file pill. A clicked locale applies immediately. Clicking outside (or the Globe again) closes silently. The picker paints as the top-most overlay so it covers chat / status / canvas.
- Multi-script chrome strings (한국어 / हिन्दी / ไทย / Tiếng Việt) render against per-codepoint typeface lookups (`FontMgr::match_family_style_character` cached per `i32` in `NativeBackend`), with each string broken into contiguous-typeface segments before draw.
- Locale tables are hand-maintained in Rust, and each locale is **four files, chained by fall-through**: the main table `<locale>.rs` ends its `match` with `_ => return super::<locale>_git::lookup(key)`, the Git shard ends with `_ => return super::<locale>_panel::lookup(key)`, the `_panel` shard ends with `_ => return super::<locale>_collab::lookup(key)`, and the `_collab` overflow shard ends with `_ => return None`. The catalog size per locale is asserted exactly by `catalog_integrity_tests.rs`. Every build compiles all 15 tables.

  **Adding a new key: put it in `<locale>_collab.rs` (the terminal overflow shard), in all 15 locales.** The main tables sit close to the repo's 800-line ceiling (`zh_cn.rs` and `en.rs` are 775 lines), so new entries do not belong there — the `_panel` shards exist precisely to absorb overflow and have room. Only edit a main or `_git` table when you are changing the wording of a key that already lives there. Then bump the expected count in `catalog_integrity_tests.rs` and run:

  ```sh
  cargo test -p de-i18n
  ```

  Catalog integrity tests enforce the exact cross-locale key set across all four shards, reject duplicate or unsupported match arms, and require every translation to preserve the English placeholder set. The `i18n/mod.rs` tests were split into sibling modules alongside it (`tests.rs`, `catalog_integrity_tests.rs`, plus per-feature key guards: `figma_property_panel_key_tests.rs`, `html_import_key_tests.rs`, `missing_fonts_key_tests.rs`, `preview_device_key_tests.rs`, `vector_fidelity_property_keys.rs`) — add a feature's key guard next to those rather than growing `mod.rs`. `tools/convert-locales.py` is a deliberate failing shim because its retired TypeScript source no longer exists. Runtime lookup still falls back through English and then the raw key for debug visibility, while the tests prevent shipped locale gaps.

## Tool rail slots

Two rail buttons stand for several tools (`ToolSlot::{Shapes, Draw}`, `editor_ui.tool_slots`): each shows the tool it carries, which a press picks up; pressing it again while that tool is active, or a right-click, opens its menu (`ShapePicker`, one per slot, `toggle_tool_menu`). A shortcut or the palette that picks one of its tools makes the slot carry it (`ToolSlots::carry`). A corner tick marks a slot. Menu rows are `ShapeChoice::Tool` or `OpenIconPicker`; a press outside closes the menu. `Toolbar::size()` and `slot_rect` answer for the rail's boxes; there is no width constant.

## Chrome density

`ChromeMetrics` (`de-editor-core/src/chrome_metrics.rs`) holds the chrome's row heights, text sizes, radii and panel widths, one table per `ChromeDensity`: Compact (default) and Comfortable. The choice is `editor_ui.chrome_density`, set in Settings → General and saved in `~/.design-editor/ui.json` by `de-host-desktop/src/ui_prefs.rs`. The property panel reads its table through `widgets/chrome_density.rs`: `PropertyPanel` keeps its density and enters it in every method that takes a `Rect`, so paint and hit-test measure alike. A new method that takes a rect must do the same (`let _density = self.density_scope();`). The left panel (tab row, pages, layers, Agent tab), the composer over the canvas (below), the file and action pills, the tool rail, the command palette, Home (`HomeLayoutInput::density`) and the Settings window do it too; `LEFT_PANEL_WIDTH` (288) is the panel's default in both densities. Comfortable puts the label of a number field above it (`field_label_height`), Compact inside it; a label that is cut there is shown whole in the tooltip on hover. A layout that is cached must have the sizes it read in its key (`CanonicalKey::step_h`, the layer panel's snapshot key).

### The composer over the canvas

While the rail shows anything but the Agent tab, `AIChatPlaceholder` is the composer (`composer_only`). `ai_chat_composer.rs` resolves every box once (`ComposerLayout`): the pill, the bar above it (Open chat / New chat / Earlier while focused; the running step and Stop while a turn streams, `ai_chat_composer_run.rs`, "Step n of m" only for a turn that lists steps ahead; how the last unseen turn ended, below) and the permission / MCP band. It is anchored to the bottom edge of the rect, so the height the host asks for (`composer_only_height`) is the same layout asked where its top is. `ai_chat_composer_paint.rs` paints it, `ai_chat_composer_hit.rs` answers hits, hover, the pointer and tooltips, `ai_chat_composer_text.rs` wraps the draft and owns its caret. The docked chat's own rows are separate (next section); the shared methods (`composer_card`, `input_text_rect`, `footer_layout_with`, `style_chip_rect`, …) branch on `composer_only`, so menus, popups, IME and the wheel need no second path. The rect is wider than the bar: ask `surface_contains`, never `rect.contains`, whether the chat covers a point. A tight row gives way in a fixed order (`composer_row`). In a window so short that the tool rail reaches down to it, the pill starts beside the rail (`host_canvas_geometry::composer_pill`). The context panel opens from the last row of the "+" menu, here and in the docked chat. Focus changes the pill's width, so the press that gives focus only places the caret; a selection drag starts from a press into the focused pill.

A send from the pill stays on the canvas: `EditorState::send_chat_draft` leaves the rail alone and blurs the draft, so Escape and tool shortcuts go to the canvas; pressing the text while the turn runs focuses it again. The chat's own Send and Enter go through it (Home, the workspace's retry and the scene template call queue their turn with `begin_send` directly), and it is `begin_send` alone when the chat is pinned. Enter in the pill does nothing while a turn runs, or while the canvas has the keyboard. `chat_reply_notice.rs` (core) is what keeps the outcome from getting lost: `sync_reply_notice`, once per frame, marks a chat whose turn runs while it is not on show (`ChatState::reply_unseen`), and `reply_notice` returns the one that ended last as one line (answer, question or error) for the bar. The reply is read once, when its turn ends (`ReplyOutcome`), not per frame; `ChatMessage::answer_from` is where its closing words start. Whoever replaces a reply's text uses `ChatMessage::replace_content`, which moves the offsets along. Do not add an "ended" event for it: turns end in many places. Opening the chat, a new send, Stop and the bar's ✕ clear it.

### The Agent tab

Pinned into the left panel, `AIChatPlaceholder` is a title row (`ai_chat_panel_header.rs`: the chat's name with the history button, one target that opens the list of chats, and New chat), the transcript, and the docked composer: one card holding the chips, the draft, staged attachments and the "+ · @ · model · send" row (`composer_card`, `footer_layout`). "@" types an `@` at the caret and opens the mention popup (`EditorState::begin_chat_mention`). Glyph buttons name themselves in a tooltip after the same dwell as the composer's (`paint_panel_tooltip`). Steps and tool calls are plain rows with their status glyph first (`ai_chat_transcript_activity.rs`); layout decides a row's height from the density, paint and hit-test read the rect it laid out.

## PropertyPanel input editing

`Document.ui` carries the focused property field and a shared text input state:

- `property_focus: Option<PropertyFocus>` — `PositionX / PositionY / Rotation / PositionR / SizeW / SizeH / Opacity / FillHex / StrokeHex / StrokeWidth`. **All 10 variants are wired end-to-end:** numeric focuses go through `Document::commit_property_edit` (`PositionR` writes `node.corner_radius`), hex focuses through `set_selected_color(is_fill, color)`.
- `property_input: TextInputState` — live keystrokes, caret, select-all, blink, and composition state accumulate here. `apply_text` is focus-aware:
  - Numeric focuses (Position / Size / Rotation / Opacity / StrokeWidth) gate `[0-9]`, leading `-`, and a single `.`.
  - Hex focuses (FillHex / StrokeHex) preserve a sticky `#` prefix, accept `[0-9a-fA-F]` only, and cap the draft at 7 chars (`#RRGGBB`). No select-all-on-focus — backspace removes one char at a time, typing appends one.
  - `Padding` (the Auto layout `Pad` field, #83) takes digits, `.` and spaces: a CSS shorthand of 1–4 values (`16`, `96 120`, `8 16 4`, `8 16 8 4`), parsed / formatted by `de-editor-core/src/padding_shorthand.rs` and committed through `commit_padding_shorthand`.
- `property_input_draft` / caret fields are legacy mirrors while older preset-name and compatibility paint paths are retired.

Hex parsing is forgiving: `parse_hex_color` zero-pads 1-5 char inputs to 6 and expands CSS shorthand `#RGB` → `#RRGGBB`, so mid-edit commits don't visibly "reset" the colour.

`PropertyPanel::for_selection_at(doc, now_ms)` is the entry point. The host calls `panel.hit_test(panel_rect, point)` to map clicks onto a `PropertyFocus`, and `panel.hit_test_action(panel_rect, point)` to map clicks onto a `PropertyPanelAction`. Commit on Enter, discard on Escape, auto-commit on click outside the property panel.

### Buttons + checkboxes — `PropertyPanelAction`

```
PropertyPanelAction
├── SetFlexLayout(FlexLayout)        Free / Vertical / Horizontal
├── SetSizing { width, mode }        Fixed / Fill / Hug, from the menu at the end of W or H
├── ToggleSizeClipContent
├── ToggleLayoutAlignPopover         Auto layout header button → 3×3 grid + Packed / Space between / Space around
├── ToggleFillMenu(index)            a fill row's `⋯` menu
├── ToggleFillTypePicker(index)      the menu's type trigger
├── SetFillType { index, fill_type } Solid / LinearGradient / RadialGradient / Image / …
└── ToggleExportSection              Export header "+" / "−"
```

The hit-test walker `action_button_rects_with_fill_picker(panel_rect, visible, …)` lives in `property_panel_layout.rs` and emits one `Rect` per action. **Every y-walk starts each section at `section_tops(...)`** (`property_panel_section_tops.rs`, built from the `VisibleSections` height helpers: `property_panel_component_sections`, and one `section_height` per section module): the action walker, `editable_input_rects`, the text section's anchor walk and `PropertyPanel::paint`, which `debug_assert`s that each painted section ends at the next top. Fill rows step through `fill_row_tops`. Open popovers (the Layout menu, a fill `⋯` menu) win `hit_test_action` over the sections they overlap.

### Fill rows and the `⋯` menu (#83)

Each fill is one row (`fill_row_rects`): swatch, hex in JetBrains Mono (`text_metrics::MONO_FONT_FAMILY`; a gradient / image fill shows its type instead), opacity, the colour-variable button on an unbound primary fill, `⋯` and `−`. A bound colour shows the variable's name, which opens the variable list. The menu (`property_panel_fill_menu.rs`, `editor_ui.fill_menu_open`) holds the type and blend triggers, move up / down and remove; the fill-type and blend pickers anchor to those triggers through the action walker, so the menu stays open under them. A focused hex keeps the mono face because `BaselineAdjustingBackend` can override the family jian's `TextInputView` draws and measures with. Bodies under the primary fill:

- **Solid** — none (the hex is on the row).
- **LinearGradient** — Angle row + 色标 header + 2 default stops.
- **RadialGradient** — 色标 header + 2 stops (no angle).
- **AngularGradient** (#7) — Angle row (the start rotation, 0° = 12 o'clock, clockwise) + 色标 header + stops, like Linear. Native paints a skia sweep, web a CanvasKit `MakeSweepGradient`, HTML export `conic-gradient`, SVG export a wedge `<pattern>`, PPTX rasters it.
- **MeshGradient** — Rows and Columns steppers over a two-column grid of vertex swatches (`property_panel_fill_mesh_shader.rs`); a swatch click opens the HSV picker through `ColorTarget::GradientStop(i)`, because the snapshot lists mesh vertices as the primary fill's `gradient_stops` (#90). A stepper (`EditMeshLattice`, core `mesh_lattice.rs`, #142) adds or removes a whole row / column, 2–5 per axis: an add inserts the middle line with neighbour-midpoint colours, a remove drops the middle interior line, corners never move, and the stops are rewritten row-major (a missing vertex becomes transparent, as rendered). One undo step each through `updates_document`.
- **Shader** — one preset row (Noise = the `turbulence` preset, Fade, Glow: `de_editor_core::shader_presets`). A custom program adds a trailing **Custom** cell (#141): picking a preset stashes the program per node in `editor_ui.custom_shader_bodies` (UI state, cleared on document replace), and Custom restores it as an ordinary undoable edit. Under it (#164, `property_panel_shader_body.rs`) one row per user uniform the SkSL declares, read from the doc comment in front of each `uniform` (`de_editor_core::shader_uniform_specs`: `@label`, `@range a, b` / `@min` / `@max`, `@color` or `layout(color)`, `@default`; `size` / `time` / `mouse`, `@time` / `@mouse` / `@resolution` and `uniform shader` children get none): a ranged float is a slider + number (`DragShaderUniform`, first step snapshots history), other floats / vectors are numbers (`PropertyFocus::ShaderUniform`), a colour opens the HSV picker (`ColorTarget::ShaderUniform`). The fill walkers carry the row count in `gradient_stop_count` (`primary_body_items`). Then the **Code** row: it opens the floating source editor (`widgets/shader_source_editor.rs`, state + keys in core `shader_source_editor.rs`; Enter keeps the indent, Tab indents, Apply is one undo step and keeps it open, Close / Escape drop the draft) and shows whether the program compiles. Core has no SkSL compiler: each frame the hosts compile the sources the panel shows (`shader_check::refresh`, native `RuntimeEffect::make_for_shader`, web `opCk.shaderCompileError`) and the panel reads the cached result. Writes go through `EditorCommand::SetShaderUniform` / `SetShaderSource` (`shader_edit.rs`, checked against the declarations), also MCP `set_shader_uniform` / `set_shader_source`.
- **Image** — trigger row (thumbnail + current mode name) opening a 220px popover (`property_panel_image_fill.rs`): mode toggle (Fill / Fit / Crop / Tile / Stretch for image fills, `ImageFillMode::modes_for`; an Image node has no Stretch; Crop enables drag-to-reframe on canvas with edge clamping), Tile scale input, upload well, 7 color-adjust sliders + reset. Schema `ImageFillBody.transform` is honored by both skia and CanvasKit renderers.

`fill_body_height_with_stops(fill_type, stops)` returns the body height per variant. Outside clicks close the menu and pickers through the hosts' dismiss tiers in `apply_press`; Escape closes a picker first, then the menu.

The grouping (#402), the same in both densities; only the sizes differ:

- **Position** (`property_panel_position.rs`): X, Y, rotation, the flips, lock; path operations in its title.
- **Layout** (`property_panel_flex.rs`, one private `rects()` for paint and both walkers): W / H with their sizing mode at the field's end (`InteractionMenuTarget::Sizing`, `PropertyPanelAction::SetSizing`), direction segments (a text shows its growth there), the 3x3 alignment grid beside gap and padding. The title's button opens `property_panel_layout_menu.rs`: distribution, Wrap, Clip content.
- **Appearance** (`property_panel_appearance.rs`): opacity, radius, the shape's own numbers, the per-corner grid. Smoothing, blend and mask are "more" rows: `editor_ui.inspector_sections.appearance_more` shows them, and so does a node that uses one.
- **Stroke, Effects, Interactions** without content, and **Export** and **Code** while closed, are only their title.
- An instance starts with **Component**, **Properties** and **Slots** (`property_panel_component_sections.rs`, `property_panel/component.rs`). Its icon-only buttons say what they do through `PropertyPanel::action_tooltip`.

A one-line field is painted by `property_panel_field.rs`; a label gives way to its value.

Wrap and grid (#379, kemalcalak/jian#29): containers take `wrap` + `rowGap` (flex rows that break lines) and `layout: grid` with `columns` / `rows` (`GridTemplate`: a count, a track array, or a CSS list; tracks px / `fr` / `auto` / `minmax`), `columnGap` / `rowGap` (falling back to `gap`); children take `gridColumn` / `gridRow` (`2`, `"span 2"`, `"1 / span 3"`) and `justifySelf` / `alignSelf`. jian's `layout/grid_style.rs` maps them onto taffy. Panel: a Grid direction segment, then `Columns` and `Rows | Row gap` rows; horizontal has Wrap in the layout menu and, with it on, a `Row gap` row (`property_panel_flex.rs`, `property_panel_layout_menu.rs`; writes in `command_layout_grid_prop.rs`). Taffy 0.5 does not report grid tracks, so `de_editor_core::grid_geometry` rebuilds tracks and cells from the laid-out children; the canvas draws them over a selected grid (`canvas_grid_overlay.rs`) and MCP `snapshot_layout` reports `grid` / `cell`. A drag inside a grid or wrapping row reorders in reading order (`drag_flow_reading.rs`, `FlexDirection::Flow`). The HTML importer maps CSS grid and `flex-wrap` to these modes (`mapper_grid_layout.rs`, `mapper_wrap.rs`; measured in `de-pen-loader/src/html_import_grid_scene_tests.rs`), the loader's fit-content repair leaves wrap / grid containers to the engine, and codegen emits CSS grid / flex-wrap (CSS + Tailwind) plus `GridView` / `Wrap`, `LazyVGrid`, `LazyVerticalGrid` / `FlowRow` (`codegen_flow*.rs`).

Interactions and Motion (#154): the Interactions section lists one row per authored trigger (Tap = `onTap`, Hover = `onHoverEnter`, Long press = `onLongPress`) with its action (Navigate to a page screen / Back), plus a Slide | Fade row under a navigate (the verb: `push` slides, `replace` cross-fades). Its "+" lists the unauthored triggers and "Animation"; the Motion section (`property_panel_motion.rs`) appears below once the node has `animations`. Since #190 every localized control owns its row so the longest of the 15 translations fits (a test sweeps them): an animation is property dropdown + remove / trigger dropdown / From | To / Duration / Delay (`PropertyFocus::MotionValue`), a custom one is label + remove / trigger, the node transition is label + remove / easing / duration, and the Slide | Fade cells take their whole row. `MotionProperty::Fill` tweens a hex colour (From / To on a row each, `PropertyFocus::MotionColor`; a new one starts at the solid fill and ends 20% darker, lighter when near black). One popover serves every row (`editor_ui.interaction_menu_target`, `property_panel_interactions_menu.rs`), so the hosts' popover routing is unchanged; it drops below its row when it fits the section viewport, else opens above, else is pinned inside (`interaction_menu_viewport`, the fill-type picker's bounds). Navigate targets leave out the screen holding the selection. The writes live in core (`interaction_edit.rs`, `motion_edit.rs`) and rebuild the whole `events` / `animations` value through `PatchNodeData` (a shallow merge would drop sibling handlers); they are in `updates_document`, one undo step each. Since #176 a trigger's popover also offers Scroll to <section> (`scroll_to`, the named frames under the selection's page root, `document_section_targets`), Open URL (`open_url` with a URL input row, `PropertyFocus::InteractionUrl`) and Change to <trigger> (moves the actions, `move_selected_interaction`); the "+" offers Transition, the node-level `transition` (easing dropdown + duration, `transition_edit.rs`, `PropertyFocus::TransitionDuration`) shown at the top of the Motion section. The orchestrator's tap wiring (`wire_screen_navigation::apply_on_tap`, also used by the web-link and backfill passes) merges into the node's existing `events` the same way.

Prototype links (#371): `de_editor_core::interaction_write` (`EditorCommand::Interaction`) sets or removes one trigger's actions on any node by address (an id, `inst/child` path or `inst__child` anchor, on any page through `page_id`), rebuilding the whole `events` block; instance roots and descendants go through the panel's instance-write scope, so the write lands in `descendants`. `interaction_graph::flow_graph` is the document's flow graph (screens, links with resolved targets, broken links with a reason) over expanded instances, routes resolved within the link's page (marked screens, then unmarked top-level frames by their name's route; a master's link against every page). MCP `set_interaction` / `remove_interaction` / `list_interactions` (`de-mcp/src/interaction_tools.rs`; a navigate `to` is a route, frame id or name, and an unmarked frame is marked in the same batch), guide `get_guidelines` topic `interactivity` (`knowledge/interactions-mcp.md`). A master's `scroll_to` aimed inside the master follows into each instance's id space at expansion (`ref_scroll_targets.rs`), and a new start screen moves the page's navigates along with the routes (`route_rename.rs`). The editor canvas draws the selection's links (or the page's with View / File menu ▸ Show prototype links, `editor_ui.prototype.show_links`) as arrows with trigger labels, Back / Open URL badges and red broken badges (`widgets/canvas_prototype_links.rs`, cached per document revision, culled, never in exports). The Interactions rows name the target screen and carry a jump button (`GoToInteractionTarget`: select, then the desktop host frames `prototype.pending_frame`). Preview shows a "→ Pricing" / "Back" / "Opens example.com" tooltip at the pointer (`de-preview-core/src/link_hints.rs`, `browse_chrome::paint_link_hint`, off through the browser bar's link button) and every hotspot while Alt is held (locked overlay nodes, never hit). `capture_preview` taps by id, instance path or layer name.

Overlays (#372): `open_overlay {target, position, offset, closeOnOutsideClick, background, animation, direction, duration}` / `swap_overlay {target}` / `close_overlay` are plain `events` actions; `de_editor_core::overlay_action` is the one parser and writer every surface uses (`center` default, six edge anchors, `manual` = trigger bottom-left + offset; `background` a `#RRGGBBAA` dim). The panel picks Open / Swap overlay… → the frame list (`InteractionMenuTarget::OverlayTarget`, every page's top-level frames and instances, `overlay_edit::overlay_targets`), then shows Frame, a position grid + Manual, Close on outside click, No background | Dim (+ hex, `PropertyFocus::OverlayBackground`), Instant | Dissolve | Move in (+ edge) rows (`property_panel_interactions_overlay.rs`, writes `set_selected_overlay_option`). The flow graph lists them (`FlowAction::{Open,Swap,Close}Overlay`, targets resolved on any page, options in `FlowLink::overlay`), MCP `set_interaction` builds them (`de-mcp/src/interaction_overlay.rs`), the canvas draws them dashed or badges a frame on another page. Preview (`de-preview-core/src/proto_overlay{,_scene,_input}.rs`) registers the three actions on the session's own jian registry (allowlist widened) and wraps `runtime.nav` so `pop` closes the top overlay; content is laid out from the source document at open (refs, tokens), never mounted: the session hit-tests it and runs its tap / hover lists through `spawn_lifecycle`. Overlays stack (the same frame never twice), an outside press closes when allowed and is blocked otherwise, Esc (native escape ladder) / Back / `go_back` close the top one and Forward reopens it, a screen switch closes all, a tall one scrolls inside itself. They are composed on top of the screen board (`compose_prototype_overlays`: Canvas paint, `capture_preview`) or painted in the device frame's last pass over the whole screen, strips included (the host maps presses there through the scrolled surface while overlays are open). The HTML export (`de-codegen/src/flex/overlays.rs`) marks triggers with `data-de-overlay-*`, emits each reachable overlay once as a hidden fixed layer and ships a small player (stack, anchors, dim, outside click, Esc, history Back, swap, animations).

Model-only options the panel exposes since #90: the Position section's flip buttons (core `selection_flip.rs`, also Shift+H / Shift+V), the Stroke section's style rows under the colour / width rows (`property_panel_stroke_style.rs`: Inside / Center / Outside, then Cap / Join / Dash rows from #89; the Dash row is Solid / Dashed / Dotted presets, a custom pattern highlights no cell; Dotted writes a Round cap and a None / Square cap click while Dotted is active switches the dash to Solid, #141), and Inner shadow in the Effects add menu (MCP: `add_node_effect` `kind: inner_shadow`, the same body via `fills::panel_shadow_body`, #142). The arms dispatch from `property_panel_dispatch_paint.rs`; segmented rows share `property_panel_segments.rs`.

Rich stroke paints (#13): a stroke whose paint is more than one plain solid keeps its stack on `SceneNode::stroke_fill_layers` (loader: `StrokePayload::fill_layers`). `canvas_viewport_stroke_paint.rs` lays the stack over the stroke's outer box with the node-fill painters, then masks it with the stroke geometry drawn in white (`push_mask_source_layer`); every primitive's stroke code goes through `with_stroke_paint` and only takes the colour it is handed. SVG / HTML / PPTX exports keep the solid fallback colour.

Linear burn / linear dodge (#14) have no skia or CanvasKit built-in: both run as SkSL runtime blenders (`de-host-native/src/backend/skia/blender.rs`, the same programs in `op_ck_bridge.js`, a test keeps them in sync), falling back to Multiply / Plus. HTML export writes `plus-darker` / `plus-lighter`.

Placeholder frames (#16): `FrameNode.placeholder` (pen.dev's flag) paints the generation-scan panel and sweep under the frame's children on the editor canvas only (`canvas_placeholder.rs`, inside `canvas_viewport`'s `with_overlay` scope), at 20 fps through `canvas_shader_clock::mark_animated`.

Annotations (#12): `note` / `context` / `prompt` are `PenNode` variants sharing jian's `NoteNode` (content, size, text style, a prompt's `model`; kemalcalak/jian#13). `PenNode::type_tag()` names every kind in one table, `PenNode::annotation()` / `is_canvas_only()` let consumers treat them together; `PenNode::is_canvas_only_tag` is the one tag list that `de_editor_ui::canvas_only` and codegen's JSON strip read. The loader builds `NodeKind::Other(tag)` (`annotation_to_payload`); `widgets/canvas_annotation.rs` paints the sticky card (light / dark palettes per kind) only inside the editor canvas (`with_annotations`, like `canvas_placeholder`), so PNG / PDF exports and screenshots leave them out; SVG / HTML / PPTX skip them through `canvas_only::is_canvas_only`, codegen through `node_hidden` and `strip_canvas_only_json`. The body is a derived text node (`annotation_body`), so inline editing (double-click) uses the text editor. Toolbar Note tool (N) drops a 240×160 note; the panel's Annotation section (`property_panel_annotation.rs`, core `annotation_edit.rs`) switches the kind and edits content / model. pen.dev import keeps all three kinds.

Live browser node (#20): `PenNode::Browser` (jian `BrowserNode`: `url`, `deviceId`, `zoom`, `scrollX` / `scrollY`, width / height, `cornerRadius`, `stroke`, `effects`; pen.dev's `browser`) is canvas-only like the annotations. The loader builds `NodeKind::Other("browser")` with the frame, corners and stroke, and the address / device on the widget descriptor (`de-pen-loader/src/adapter/browser.rs`); `widgets/canvas_browser.rs` paints the page box only inside the editor canvas (`canvas_annotation::editor_canvas_dark`) and the preview (`browser_preview::with_clip`, see "Preview pages (#324)"), and its drop shadows go through the shared pass (`shapes::casts_drop_shadow`). Device presets and the url / zoom / scroll rules live in `de_editor_core::browser_devices` (a known preset resizes the node; an unknown pen.dev id is kept), the writes in `browser_edit.rs` (one `PatchNodeData` each). The panel's Browser section (`property_panel_browser.rs`) edits URL, device (Desktop / Tablet / Phone), zoom and scroll; the shape menu's Browser row is `Tool::Browser` (drops 1440 × 900). MCP `insert_node` takes `kind: browser`; the pen.dev import keeps browser nodes (no longer in `DROPPED_KINDS`).

Live pages (#20): the painter notes the browser nodes its last page frame showed and draws the newest snapshot (`widgets/browser_textures.rs`, through `canvas_viewport_image::paint_cached_raster`); it never renders anything itself. Both hosts drive the shared `widgets/browser_render_queue.rs` once per frame: a quiet frame compares a stamp (document revision, reload generation, load gate, visible set) and walks nothing; a changed `de_editor_core::browser_live::BrowserRenderRequest` key is returned for rendering (300 ms debounce, a first picture or Reload at once, at most two in flight, failed keys not retried) and the result goes back through `finish`. On desktop (`de-host-desktop/src/browser_render_host.rs`) workers render with the user's headless Chrome / Chromium / Edge / Brave through the new `de-browser-render` crate (own thin CDP client on `tungstenite`, `DE_BROWSER_PATH` override, one process-wide browser, `BrowserPool::shared`, ended by `start_idle_reaper` after 60 s without renders or open tabs, on app or daemon exit, and on Unix by a `sh` watchdog when the app dies without exiting) and wake the loop with `DesktopEvent::BrowserFrameReady`; the decode and pan-cache refresh are the image path's (`raster_generation`). Off-screen nodes are never noted, so never loaded. A document opened from disk that holds browser nodes keeps its pages held (`EditorState::hold_browser_pages_if_any`, called by the desktop open; MCP `browser` refuses its nodes meanwhile) until the panel's Load pages row (`AllowBrowserPages`) or a typed address; Reload is `ReloadBrowser`. Measured: a quiet pump with 50 visible browsers ~40–60 µs per frame (debug), first render with browser start ~1.4 s, warm render ~0.2 s, and a page answering after 6 s caused no frame over 32 ms (`DE_SLOW_FRAME_LOG=1`).

Live streams (#324): like pen.dev, a browser node on the canvas plays live only while it is selected (in Preview every page on screen does, see "Preview pages (#324)"), or interactive ( `BrowserLiveState::interactive_node`, the hook phase 4's interaction mode sets; interactive implies live); every other node keeps the snapshot queue's still. `de_editor_core::browser_stream` holds the rules: `pick_live_pages` (selected or interactive nodes on screen, at most `MAX_LIVE_PAGES` = 3 of a multi-selection, interactive first, then the larger ones on screen), `stream_tier` (desktop 30 fps; frames up to 2048 × 4096), `stream_frame_width` (on-screen width × DPI in power-of-two steps from 128 with shrink slack, so zooming re-encodes only across a step) and `BrowserStreamSpec` (the snapshot request's layout plus a quarter-stepped device scale for own tabs, frame size and rate). The "Live pages" switch (Settings ▸ General, `BrowserLiveState::live_pages`, on by default, desktop `ui.json`) turns streaming off. `widgets/browser_stream_queue.rs` is the shared scheduler: hosts pump it after the snapshot queue (its visible set and the painter's on-screen sizes, `browser_textures::visible_size`) and carry out Start / Update / Stop; a quiet frame walks nothing. A Stop with `keep_frame` (deselected, scrolled away, window unfocused or hidden) keeps the last frame up as the node's picture until the next still lands (`browser_textures::end_live`, cleared by `install`), so the canvas never flashes back to an older still; the setting off, held pages, a lost page or a new document drop it (`forget_live`). Each streamed node has one stable texture id (`browser_textures::live_texture`); a host overwrites it with each decoded frame (latest wins, never the data-url cache) and marks it with `set_live_frame`; the painter draws it when resident, else the still snapshot, and a running stream records its box with `canvas_animation_regions::record_live`, so the native host keeps a retained canvas layer (`rest_animation_layer_wanted` takes `AnimationRegions::live`) and a landed frame repaints only that node's region; `NativeBackend::install_live_raster` keeps the raster generation for a replacement (bumping it only for a slot's first frame) so the layer's full restore never runs per frame. Desktop (`de-host-desktop/src/browser_live_host.rs` + `browser_live_driver.rs`): one driver thread per streamed node owns its `de_browser_render::PageStream` — on the MCP tool's kept-open tab for the node (`PageSessions::is_kept` / `stream`, key `browser_stream::node_page_session_key`, kept at 1×) when the agent opened one, else on its own tab, moving onto the MCP tab once one appears — decodes each JPEG off the UI thread and wakes the loop with `BrowserFrameReady`; the next frame is taken only after the UI installed the last (backpressure), frames of a stopped stream are dropped, and focus loss (`WindowEvent::Focused`), occlusion or a zero-size window pause the streams. Zoom steps retune a running stream (`set_settings` / `set_viewport`), never reopen it.

Interaction mode (#324, phase 4): like pen.dev, a click selects a browser node (selected = live) and a double-click on it enters interaction mode (`EditorState::enter_browser_interaction`, from either host's canvas press double-click arm; `de_editor_core::browser_interact`); the node becomes the single selection and `BrowserLiveState::interactive_node`. Escape, any press off the page (canvas or chrome, so keys stop going to the page once a panel field is clicked) or any selection change leaves it (`sync_browser_interaction`, once per redraw). Only a browser with an address, its pages allowed and live pages on can be driven. The canvas marks it with a 3 px accent ring just outside the box and hides the resize handles (`canvas_selection_overlay::paint_interaction_ring`). `widgets/browser_interact_flow.rs` (`BrowserInteraction`) is the shared routing: pointer, wheel and key events over the node's box (not over a floating card) become `de_editor_core::browser_input::BrowserInputEvent`s in the page's CSS px (`PageMapping`: the layout viewport fills the node box; the canvas zoom enters through the screen → document step, a wheel scrolls the page one screen px per screen px), a press on the page keeps the pointer until its release, the page gets its own click counts, and moves / wheel steps coalesce (`InputBatch`). The canvas never sees those events, so it cannot pan, zoom or drag the node from inside. Desktop: `app_handler/browser_interaction_events.rs` offers every window event to it first (winit keys in DOM terms: `browser_input_keys.rs`; IME composition is not enabled for the page yet, keys carry their text; AltGr types), and `BrowserLiveHost::send_input` hands the batch to the node's driver thread, which wakes its frame wait (`PageStream::interrupt_handle`) and sends the calls (`de_editor_core::browser_input_cdp`: `Input.dispatchMouseEvent` / `dispatchKeyEvent` with a Windows key code, macOS editing commands such as `deleteBackward` / `selectAll`, `Input.insertText`) on a connection of its own to the stream's tab (`PageStream::input` → `de_browser_render::PageInput`, `Input.*` only; a JavaScript dialog the input opens is answered at once, since a headless tab shows none: an `alert` / `beforeunload` is accepted, a `confirm` / `prompt` cancelled, so a click never says yes for the user), so it always reaches the page on screen (the MCP tab when the stream shares it). `PageInput` maps each mouse position from the frame's px to the page's layout-viewport CSS px through the tab's visual viewport (`Page.getLayoutMetrics` `cssVisualViewport`, re-read for every press, else at most 100 ms old): a Tablet / Phone tab lays a page without `width=device-width` out 980 px wide and shows it scaled down, and unmapped clicks landed beside the field they aimed at, so it never took focus (wheel deltas stay in frame px; the `--ignored` tablet test covers it). No button or key is left held on the page: every input queue (the desktop driver's `browser_live_input.rs`) holds at most `MAX_QUEUED_INPUT_EVENTS` (4 × `MAX_INPUT_EVENTS`), past which `InputBatch::extend_within` cuts it down to the last release of each button or key and every press still waiting for one (`browser_input::keep_held_state`; a dropped click leaves its release, which a page that never got the press ignores), and input a call did not get through goes back the same way (`restore_held_state`) and is tried again on a new connection after `INPUT_RETRY_AFTER_MS` (a call Chrome refuses is skipped, not retried). A stream that ends takes its page with it, so nothing is held there any more. A button still held when the mode ends (or the window loses focus) is released on the page. Rotated or flipped nodes are mapped as upright boxes. The real-Chrome click-and-type tests (Desktop and Tablet layouts) are `--ignored` (`page_input_chrome_tests.rs`).

Preview pages (#324): in Preview (▶) a browser node behaves like an embedded page. The preview painter shows its page (live frame, else still; light placeholder) in every pass: `de-preview-core`'s `paint_scene`, `paint_framed` (content and pinned strips) and the screen-transition layers run inside `widgets/browser_preview.rs::with_clip(<pass clip>)`, and `canvas_browser` calls `browser_preview::note`, which records the node's on-screen box (and the part inside the clip) and notes it for the snapshot and stream queues — but only inside a host's preview frame (`browser_preview::begin_frame` / `end_frame`, both hosts' preview paint arm), so `capture_preview` and tests never move the editor's visible set. Preview has no selection: the stream queue makes every page the preview frame showed a candidate (`LiveCandidate::in_preview`: live and interactive), at most `MAX_LIVE_PAGES` = 3, the larger on screen first, at the same tiers; the "Live pages" switch off or held pages leave stills, and leaving the preview stops the streams (their last frame kept until the still lands). Opening the preview ends the canvas interaction mode (`sync_browser_interaction`). Input needs no double-click: `BrowserInteraction`'s `preview_*` methods (`widgets/browser_interact_preview.rs`) route pointer, wheel and keys over any page whose live frame is on screen (`PreviewPage::live`; a page still loading takes none) through a `PageMapping` over its box on screen, so the preview's camera or device frame enters through where it was painted and a wheel scrolls one screen px per px; a press keeps the pointer until release and gives that page the keys until a press elsewhere or Escape (a second Escape is the preview's). `EditorState::preview_page_layout` gates it like `can_interact_with_browser`. Native: `widget_host/browser_preview_input.rs` keeps the preview chrome in front (floating chrome, device switcher, browser bar, screen pills, chat) and turns pages off while a deck presents; desktop `app_handler/browser_preview_events.rs` is offered every window event first and hands the queue to `BrowserLiveHost::send_input`; `sync_preview_pages` releases a held page when the preview closes. Web paints and streams preview pages through the same flows; its page input waits for the web live client's `/api/browser/input` wiring.

MCP `browser` (#20, `de-host-services/src/mcp_serve/browser_tool{,_driver,_canvas,_canvas_shots,_fonts}.rs`), pen.dev's tool: `action` load-page / return-screenshot / return-element / cdp / screenshot-to-canvas / import-to-canvas on a browser node (`nodeId`, any page; its tab laid out like the node at 1× and following the node's address) or the tool's own page. On a node, `load-page` and `cdp` also install what the tab shows as the node's canvas picture (`browser_tool_canvas::install_canvas_picture`, keyed like the queue's request so it is kept; `browser_textures::set_ready_notifier` wakes the desktop loop), so the canvas follows the page the agent drives. Tabs stay open between calls (`de_browser_render::PageSessions`, closed after 5 min unused), so a page loaded once is clicked (`cdp` Input, DOM, Page, Runtime, Emulation, CSS, Accessibility only) and read later. load-page on a node also writes its `url` (one undo step); screenshot-to-canvas inserts an image node beside the node; import-to-canvas runs the Chrome extension's snapshot extractor in the page (download and clipboard hand-off caught) and imports it through `import_web_snapshot`'s path. A whole-page capture's root (`document.body`, 0 tall when every box is `position: fixed`) is grown, on an axis where the body box is empty, to the viewport and (height) to the bottom of its unclipped, non-fixed descendants; a body with content keeps its box; the lone-child chain of empty, unclipped wrappers above a fixed overlay grows with it (`de-html/src/snapshot_root.rs`, #323). `expandScroll: true` lays each vertical scroll container that holds more than it shows out in full for the capture (inline `overflow: visible; max-height: none; height: auto`, plus `flex-shrink: 0; flex-basis: auto` in a flex column and `bottom: auto` when absolutely placed; horizontal scrollers are left alone; restored with the scroll offsets afterwards) and marks the snapshot `expandedScroll`, which drops the clipped-scroll warning. `layout: auto` (#292) imports it as auto-layout instead of pinned boxes: `HtmlImportOptions::snapshot_auto_layout` drives `de-html/src/snapshot_auto_layout*.rs`, which reads the extractor's per-element `layout` box (flex direction, wrap, grow, padding, border, gap) and checks every decision against the captured rects (gap = smallest neighbour space, wider spaces become spacer frames, `ml-auto` a filling one, wrapped lines `row` frames, overlapping children stay `layout: none`, overlays stay placed; #298: a box that left no free space or is shrink-wrapped around its widest child hugs, `text-align` breaks alignment ties, a `truncate` run the browser cut becomes `textOverflow: ellipsis` (jian `TextNode.text_overflow`, scene `text_ellipsis`: the painter cuts the line with "…" instead of shrinking it, `canvas_text_edit::ellipsis_cut`; caret geometry keeps the whole line), and the extractor emits a form field's value or placeholder as a text run; #322: a text run sits in the flow by its px line box even when the glyphs overhang it (`leading-none`), a line whose items overlap (an avatar pulled up over a banner) is a fixed-size `layout: none` layer in the stack, and so is a flex column's band of overlapping items and a stack item with a cross offset of its own (`ml-4` beside full-width siblings); a box a CSS transform moved (`transform`, v4 `translate` / `scale` / `rotate`) flows by its untransformed layout box, which the extractor adds as `flowRect` (read with the element's own transform cleared for one measure, its style attribute restored), and is drawn where the transform put it inside a fixed `layout: none` slot of that box (a rotation or scale is drawn as before); `text-transform` is baked into the content in both modes, and the extractor finishes running animations before it walks the page; an `inline-flex` pill hugs its label: a vector icon is spaced by its element box (the inset artwork rides in a frame of that box) and a margin step under `FREE_SPACE` is a fixed spacer, not free space); a fixed / absolute box the extractor marks `escapesClip` (an `overflow` clip lies between it and its containing block: Radix's open submenu inside the menu's `overflow-hidden` panel) leaves the clipper in both modes and is placed, in front, by the first unclipped element above it (`de-html/src/snapshot_escape.rs`); folded text segments carry their `background-clip: text` background, so an inline gradient `<span>` paints its first stop, and a run one gradient paints whole (or under a clipping block) keeps the gradient as the text node's fill; lucide `<svg>`s become `icon_font` nodes in either mode when the host's catalog knows the name (`HtmlImportOptions::icon_known`, `browser_tool_canvas::icon_known`). Measured against the browser in `de-pen-loader/tests/snapshot_auto_layout.rs`. An import then makes the fonts its text names available (#301, `browser_tool_fonts.rs`): the first non-generic family of each stack goes through `load_fonts`' Google Fonts path (`FontHost::load`), one Google lacks through the page's own `@font-face` files (the extractor's `fontFaces`, fetched by the page itself with `PageOp::FetchFonts`, WOFF/WOFF2 decoded by `wuff`, registered for the session only by `FontHost::register_page_faces`, never stored; a file whose own family differs renames the family in the imported stacks); the result lists `fontsLoaded` / `fontsMissing`. Without a font host nothing is fetched. A canvas the page cannot read back (a WebGL / WebGPU one without `preserveDrawingBuffer` reads back blank, a tainted 2D one not at all) is tagged `canvasShot` with its document rect by the extractor when the host asks (`canvasShots: true`; the Chrome extension does not, so its import is unchanged), and the import puts a clipped page screenshot in as its image (`browser_tool_canvas_shots.rs`, #323): `de_browser_render::ShotTarget::Rect` captures a rect on screen as it stands, scrolls one that fits the viewport into view (two frames, scroll put back), and lays the page out beyond the viewport only for a larger one; at most 16 shots and 24 MiB per import, the first failed shot ends them, and every canvas left with its own read-back is a line in the result's `warnings` (`canvasShots` counts captured of tagged). The shot holds whatever the page painted over the canvas too. `target: selection` is refused (no element picker). Calls block their MCP connection thread, never the UI thread. The in-app design agent does not get the tool.

Script nodes (#19): `PenNode::Script(ScriptNode)` (kemalcalak/jian#17) embeds a `FrameNode` (flattened) plus `script` (the JavaScript source, inline), `scriptUri` (pen.dev provenance), `inputs` (number / bool / string values; `"$name"` binds a variable) and `scriptHash`. Everything that matches frames takes it through `PenNode::Frame(n) | PenNode::Script(ScriptNode { frame: n, .. })` (or `PenNode::frame_body()`), so it lays out, paints (scene `NodeKind::Frame`), clips, exports and is culled like a frame holding its generated children; `is_container` is false so nothing is inserted into it (the `batch_design` DSL refuses a script as a parent too).

Script nodes, program: the program declares `@input name: type = default` (`de_editor_core::script_inputs`), reads `pencil.width` / `pencil.height` / `pencil.input` and returns nodes.

Script nodes, regeneration (`de_editor_core::script_regen`): a fingerprint (FNV-64 of source, resolved inputs, size) is compared with the saved `scriptHash`. Inputs resolve under the theme in effect at the node (active theme plus node / ancestor `theme` scopes); a fixed axis runs at its size, a `fill_container` axis at the size the host's layout gives it (`LaidOutSize`; desktop: the canvas scene, file MCP: a layout built only when a script is fill-sized, `de_mcp::script_node::ScriptLayout`), a hug or unset axis at 0 (a hug box would follow the run's own output; the panel says so). `take_script_jobs` walks the document only when the document revision, the active theme or the active page moved, caches each source's hash and `@input` specs, and never hands out a second job for a running node; `land_script_output` drops a result whose fingerprint the node has moved past, assigns `<id>-<n>` ids and writes without an undo step (every snapshot already carries its own children and hash); a failed run keeps the last children and is not retried until the fingerprint changes. Variable rename / delete rewrites or freezes input bindings.

Script nodes, engine and hosts: the engine is `de_mcp::script_node` (QuickJS, feature `script`: 1 s, 16 MiB, 2000 nodes, seeded `Math.random`, output through the `batch_design` node normalizer). The desktop runs jobs on one worker thread (`de-host-desktop/src/script_node_host.rs`, `DesktopEvent::ScriptNodesReady`; an engine panic fails the run, not the worker; runs are tagged with the document epoch, and the host lands first, then take new jobs against the rebuilt scene); the file-backed MCP servers call `regenerate_stale_scripts` after each write.

Script nodes, measured in a release build (`de-mcp/src/script_node_bench_tests.rs`, 10k-node document, 20 scripts): 0.13 ms per scan, 0.2 ms with 50 KB sources, 64 ns per unchanged frame, a 2000-node run 17 ms on the worker, landing it 2 ms on the UI thread (plus the normal scene rebuild of a document edit).

Script nodes, panel: the Script section (`property_panel_script.rs`, core `script_edit.rs`) shows one row per input (text field `PropertyFocus::ScriptInput`, boolean checkbox, enum click-to-cycle), Edit script (the source editor with `SourceTarget::Script`, never sent to the SkSL check) and the run status. pen.dev import inlines the `scriptUri` file (`de-pen-loader/src/pen_dev/script.rs`) and keeps input bindings. MCP: `batch_design` / `insert_node` (`kind: "script"` or `data`) / `update_node`; guide `get_guidelines` topic `script`.

Stroke cap / join / dash (#89) ride on the scene stroke: `SceneStroke::style` (jian's `Copy` `StrokeStyle`, kemalcalak/jian#6) is filled by the scene builder (`de-pen-loader/src/layout_scene/stroke.rs`, via `de_editor_core::fills::render_stroke_style`). The canvas painter hands it to the backend with `RenderBackend::set_stroke_style` per node, dash scaled by zoom, re-sets it after the children for the container stroke and leaves the plain style when the node ends; widget glyphs, generation overlays and the reveal ghost paint plain (`canvas_viewport_paint/shapes.rs::unstyled`). Wrapping backends must forward `set_stroke_style`. Backends: `de-host-native/src/backend/skia/stroke_style.rs`, `de-host-web/src/canvaskit/stroke_style.rs` + `op_ck_bridge.js` (which sends the native per-primitive default for an unset field). SVG export writes the same style. MCP: `set_node_stroke_style`.

Text fill stacks (#179): a text node whose `fill_layers` is more than one Normal solid (`de-editor-ui/src/text_fill_stack.rs::text_needs_fill_stack`) paints the whole stack clipped to its glyphs. `widgets/canvas_viewport_text_fill.rs` pushes a composite layer, paints `paint_fill_layers` in world space over the node box (solid fallback ink in a band around it for overflowing glyphs), then draws the glyphs as a `push_mask_source_layer` (DstIn) source; `canvas_viewport_text.rs::TextPass` splits the text paint into the selection wash, the mask glyphs and the overlay (own-fill runs, IME underline, caret). Greeked text and backends without pixel masks keep the solid `fill`. PNG export shares the painter; the SVG writer (`svg_export/text.rs` + `fill_stack.rs`) puts the glyphs in a `<clipPath>` and the layers in an isolated group with `mix-blend-mode` (shader → fallback colour).

Outlined text (#282): `TextNode.stroke` (kemalcalak/jian#21) outlines the glyphs, never the box. `de_editor_ui::text_outline::text_outline_stroke` is the one rule for which text is outlined (widget text keeps its stroke as the field border, width > 0); the canvas, SVG and PPTX writers all ask it. The canvas (`widgets/canvas_viewport_text_stroke.rs`) turns alignment into paint order around the fill: outside = 2× width under it, centre = width over it, inside = 2× width over it cut to the glyphs (`TextPass::Coverage` mask; centred without pixel masks), through `with_stroke_paint` so dashes and rich stroke paints work; the dash is set unscaled in doc space, and while editing `TextPass::Caret` repaints the caret over the outline. Backends implement `Painter::stroke_text`: native strokes `ShapedSegment::outline_path()` (jian-skia merges each glyph's overlapping variable-font contours once per cached segment) and the Paragraph path for complex scripts; CanvasKit's bridge (`strokeText` / `strokeShapedText`, `canvaskit/text.rs`) strokes per-character `Path.MakeFromText` outlines merged with `simplify` and rasters browser-drawn text with 2D `strokeText` (variable fonts there keep inner contour lines, as in Chrome's own text-stroke). Exports: SVG writes the text again with no fill (`svg_export/text_outline.rs`), HTML `-webkit-text-stroke` (inside centred; outside centred over a `background-clip: text` fill), PPTX a run `<a:ln>` (centred). Lint reports a text stroke as `Info` (`detect_text_stroke`), never auto-fixed.

Layered SVG export (#407): `de_editor_ui::svg_export` writes the layer tree, so a file dropped into Figma comes back as the same layers (`svg_export/node.rs`): every exported node is one element; a container (frame, group, any node with children) is a `<g>` carrying the node's transform, opacity, blend and layer blur, with its background / image / deferred stroke as unnamed parts around the child layers; a leaf is its one primitive (or a `<g>` when its paint needs several: fill stack, outlined text, bordered image). Text is one live `<text xml:space="preserve">` per node with a `<tspan x y>` per authored line (alignment via `text-anchor`, line height, letter spacing, styled runs as nested `tspan`s), Figma's own non-outlined shape. Rect / frame paint follows the canvas order: fill stack, else `image_src` (image nodes are scene `rect`s) as `<image>` clipped to the corners, else the single fill. `icon_font` nodes are paths (`svg_export/icon.rs`; the glyph ladder is `widgets::icon_family::resolve_icon_glyph`, shared with the HTML export). The defs pass and the body pass decide with the same predicates (`node.rs`: `is_written`, `is_container`, `clips_children`, `box_clip`); filter regions cover the stroke and a container's painted content, and the view box covers shadows and blur. Drop / inner shadows and layer blur are filters in Figma's own chain shape (`svg_export/effects.rs`, σ = r / 2, outer shadows only where the canvas casts them). Inside / outside strokes inset / outset rects and ellipses. Hidden and canvas-only nodes are left out. `SvgExportOptions { layer_names, embed_images }` (`*_with` entry points, per page or node): ids from layer names as written (spaces kept, as in Figma's own export; unique with `_2`…; control characters dropped; a name shaped like a def id gets a `_` suffix; `data-name` keeps the name) and linked images whose bytes the editor holds as `data:` URLs (`svg_export/writer.rs`); `SvgExport::warnings` lists what the file leaves out or approximates (background blur, SkSL, masks, video, wrapped text, per-corner radii, unembedded links, …). Names come from the scene builder's payload (`de_pen_loader::editor_state_to_*_layout_scene_with_names`). MCP: `export_nodes` / `export_item` / `export_frames` take `format: svg` (one file per node / frame, `warnings` in the result), `execute`'s `Export(ids, "svg", dir)` writes `<id>.svg` (`ScriptRenderer::export` returns `ExportWritten { paths, warnings }`), all through `de_host_services::export_svg`; CLI `de export --format svg`, `de export-frames --format svg`. Desktop File ▸ Export SVG keeps the default options (node ids, links kept) but gets the same tree.

Shader textures (#165, `de_editor_core::shader_textures`): a fill or effect program's children are `object` (the node: in a fill the fills under it), `background` (the backdrop, mirrored past the box), an `@sdf`-tagged child (the signed distance field of the node's silhouette, in an effect of the content's alpha; red = node px, positive inside, green/blue = unit gradient, y down) and images; `@mipmap` on a child's doc comment mipmaps it. The paint side (`widgets/canvas_shader_textures.rs`) makes them through jian's `Painter` shader-texture calls (`capture_shader_backdrop`, `begin`/`end_shader_texture`, `release_shader_texture`, `shader_texture_ready`; SDFs stay across frames under a silhouette-keyed id) and binds each child by a texture id in the image-id encoding. Native draws them through redirects on `NativeFrameBackend` (`backend/frame_redirect.rs`: the frame canvas points at an offscreen surface; an object pass that samples more than `object` closes by drawing the program with every child bound, since skia's runtime-shader image filter binds one child) and stores them in `NativeBackend::frame_textures` (`skia/shader_textures.rs`, SDF via `signed_distance_field` on a read-back alpha). The CanvasKit bridge mirrors it (`frameTextures`, `opCkSignedDistanceField`). Textures keep the device origin they were made at and bind with the exact device → program mapping; a backdrop capture reads the frame's own surface (not an open redirect's offscreen), so content still inside an open save-layer is missing from it (same gap as web backdrop passes). Known limits: an effect's `@sdf` is recomputed (GPU read-back) every paint; effects still crop to the node box, where pen.dev runs them over the visual bounds; a fill's `object` has no shadows. The trait items of these calls expand from a forwarding `shader_texture_items!` macro in `frame_redirect.rs` and `canvaskit/shader_textures.rs`, because both `RenderBackend` impl blocks sit at the 800-line cap.

Shader effects (#6): `PenEffect::Shader { sksl, uniforms, visible }` runs an SkSL program whose `uniform shader object;` child samples the node's own output or whose `uniform shader background;` child (without `object`) samples the backdrop inside its silhouette (`de_editor_core::shader_effects`); an object pass may also sample the backdrop, images and an `@sdf` child (#165). The loader resolves it to scene `Effect::Shader` (`de-pen-loader/src/effects_shader.rs`, `size` always bound); paint opens backdrop passes after background blur and object passes inside the composite layer (`canvas_viewport_paint/shader_effects.rs`) through `Painter::push_shader_effect_layer`. Native runs `SkImageFilters::RuntimeShader` in device space with a wrapped program that maps back to document px (`backend/skia/shader_effect{,_source}.rs`); CanvasKit has no such filter, so `op_ck_bridge.js` redirects an object pass into a reused offscreen surface and snapshots the surface for a backdrop pass. The Effects add menu offers Shader (default pixelate program); its row has eye and remove, and under it the same uniform rows and Code row as a shader fill (#164, `ShaderTarget::Effect`; every Effects walker steps by `effect_block_height`).

Instance descendants (#166): a `Ref`'s `descendants` keys are id paths, a component child id (matched at any depth) or `nested/leaf` through nested instances, which the resolver forwards into the nested instance's own map (outer wins); an entry with `type` replaces the whole descendant subtree, a patch with `children` fills a slot (`de-editor-core/src/instance_descendants.rs`, used by render, inspector display and detach). `instance_anchor.rs` resolves a canvas anchor (`inst__child`, `inst__nested__leaf`) or an id path to the `DescendantTarget` a write lands on: `descendants[path]`, or in place inside instance-owned content (a replacement or slot children). Writes go through the panel's instance-write scope or `EditorCommand::EditInstanceDescendant` (`instance_edit.rs`: Patch / Replace / InsertChildren / Reset; the first insert into a master node replaces its default children). MCP: `batch_design` `U` / `R` / `I` and `update_node` / `batch_get` take `instanceId/childId` paths (`de-mcp/src/batch_program_instance.rs`; `R` binds `instanceId/newId`). The layer panel lists an instance's owned content under its row (`layer_panel_instance_rows.rs`, anchors, never drop targets) and the property panel offers Reset override on an overridden descendant. The pen.dev import keeps typed overrides as replacements. A `batch_design` program may name a master it inserts itself by binding or authored id in `ref` and `descendants`; both follow the insert's final ids (`import_ids::retarget_instances`; an id already in the document always means that node, so an existing master is never retargeted), and an authored `reusable` frame joins the component registry on insert (#366). MCP clients learn the workflow from `get_guidelines` topic `components` (the in-app `component-composition` skill plus `components-mcp.md`, whose worked examples `mcp_serve/components_topic_tests.rs` runs).

Instance content ids (#364): the nodes of instance-owned content are document nodes and share the document's one id space. `de-editor-core/src/instance_ids.rs` walks them (owned roots of replacements, every `children` array, nested instances inside them; a replacement root without an id of its own, or with the replaced node's id, is the master's node and is no node of its own), and every id walk that must see all ids goes through it: `walkers::collect_ids` / `max_id_walk` (so `max_node_id`, `next_node_id_seed` and `collect_node_ids`), `id_allocator::collect_document_ids`, a copied instance (`deep_clone_with_allocator` re-mints its owned ids and moves the keys) and the import id-collision rename (`de-mcp/src/import_ids.rs`). `duplicate_ids.rs` finds ids more than one node uses (`DuplicateIdReport`; `DocumentLoadReport::duplicate_ids` on open, where the desktop asks whether to repair them) and `EditorCommand::RepairDuplicateIds` repairs them as one undo step (`duplicate_ids/repair.rs`: each id stays with the use `ref`s resolve to, the first component master, else the first page-tree node, else the first instance content, so `ref` targets never move; instance `descendants` keys, segment by segment through nested instances, and `scroll_to` targets that meant a renamed node follow it). MCP: `repair_duplicate_ids { dryRun }`.

Rename layers (#383): `de-design-lint/src/layer_names.rs` owns default-name detection (`is_default_layer_name`: the editor's English kind names plus the toolbar / shape labels of all 15 locales, with `N` / `copy` counters stripped), the document-language guess (`document_locale`, from text content) and the offline rule-based namer (`propose_layer_names`, `layer_names/rules.rs`: role from kind, geometry, fills and text, rendered with the `renameLayers.role.*` words of the document's language, `Section / Title` prefixes for generic roles). Since #433 (`layer_names/{text_roles,money,reading,facts,instances,unique,walk}.rs`): a container is named after its top-most heading-like text in reading order (prominent: ≥ 20 px, or ≥ 16 px at weight ≥ 600; free-form children read in rows with a 4 px / half-height tolerance, by their boxes turned about their centres as the painter turns them, through free-form groups whose turn applies to the boxes inside), never after a price or figure (`money.rs`: currency signs, codes and local words plus billing periods in the 15 languages, words counted only beside a number or after `/`, so `Join us in 2026` or `Pro 2026` stay words while `2024 roadmap` may head a card), a hidden layer, or a text inside a nested card or button; a screen skips its header band (first child ≤ 200 px laid out in a row, two or more short texts, at most one prominent: the preview's rule plus a navigation shape, so a heading block on top is no band); the texts of one unit (screen, depth-1 section, card, button) get distinct roles in reading order (Title, Subtitle, Price, Description, Caption once each; the rest by their content or an excerpt; a button's texts by content); two or more cards side by side are `Pricing cards` when at least half hold a price, else `<heading> cards` after the heading right before them, else `Cards`; siblings are named together: a set that would share a name is each qualified with one of its own texts (`Row (HD export)`, `renameLayers.role.qualified`), one nothing tells apart keeps the plain name while free and is dropped otherwise, never numbered; in a targeted run the siblings outside the targets hold only their current names (swept over every scene template with names stripped). Since #439: `Navigation` is only the screen's header band (read through a wrapper that holds the row alone, and from the row itself, so a floating card-shaped bar counts), and a screen has one `Hero` (the first section with a ≥ 32 px text, the one right under the band when there is one); a generic role (`Row`, `Column`, `Container`) never prefixes what it holds; a small box around one label follows an authored `role` first (`button` / `icon-button` / `link`, which the HTML importer writes for `<button>` and `role="button"`, or `badge` / `tag` / `chip` / `pill`), else is an `Avatar` when it is a circle of one or two capitals or uncased letters, a `Badge` when it is compact (its height, or a line plus its vertical padding, ≤ 2.2 font sizes, ≤ 2.5 for a square around ≤ 3 characters; side padding, or what its width leaves around the label, ≤ 1.1) and neither wired to a tap / double tap / long press nor showing an action icon (`plus`, `chevron…`, `arrow-right`, …; a trend arrow or an `x` / `close` keeps a chip), else a button, so the Tailwind `sm` button (32 px at 14 px) stays one (`layer_names/label_box.rs`); since #453 a label box is read again with its place (`layer_names/label_box_context.rs`; `Place` carries the grandparent; a tap, a button role, an action icon or a call to action keeps it a button: `verbs.rs`, English by its first word, the other languages on any word, Han / Kana / Hangul / Thai inside the run, Turkish stems with their suffixes; row and table answers are kept per row in `Facts::row` / `Facts::table`, `label_box_rows.rs`): a `Cell` when its row's boxes are square, unstroked containers whose columns repeat in another row of the same table, no label of the row is a single character (keypads, calculators), and the table shows a px column, three or more such rows or a value in some cell (equal `fill` tiles of a share sheet or size picker are no table); a `<thing> slot` when its label asks for a kind of content (`placeholder.rs`: a logo / image / photo / video / avatar / sponsor word plus an asking word such as `drop` / `here` / `your` / `placeholder`, in the 15 languages; `Drop shadow` or `Upload image` are no slots) and the box is no text field (stroked with its label at the start); a `Slot` when it is one of ≥ 3 identical (fill, stroke, height, label type) iconless, fill-width boxes of a row, none acting, whose labels are placeholders or whose row follows a text naming patrons (`SPECIAL THANKS`, `Our sponsors`, `Trusted by`, `names_patrons`, 15 languages), so tabs and footer links stay buttons; and a `Badge` instead of a button when no other button or badge shares its row and it leads a row before a filling text, or is a pill opening with a price (`money.rs`) or a tag of two or more tracked capital words; identical slots for the same content share their plain name (`SiblingName::shared`), and a placeholder label never qualifies a slot's name (keys `renameLayers.role.cell` / `slot` / `slotNamed`); siblings with no text to tell them apart are told apart together, by visible fill (the first solid fill at least 10 % opaque: a colour word, or the `$variable` name) when every one differs, else by their place in the grid all the visible siblings make (Top / Middle / Bottom × Left / Middle / Right: a laid-out row or column in order, free-form boxes banded by their centres; none in a wrapping or grid layout), so a selection gets the words the lint suggests, else one keeps the plain name and the rest stay unnamed with the lint's name-it-by-hand message (`layer_names/tell_apart.rs`, keys `renameLayers.position.*` / `renameLayers.color.*`); the sweep checks the templates against their authors' own names (`layer_names_followup_tests.rs`). Instances are read through `InstanceSource` / `NamingPage` (the editor core's `DocumentInstances` materializes them with one master lookup per component; `EditorState::naming_page`; a page without instances is read in place; MCP snapshots carry `ExpandedInstances` only), so a card instance is named after what it shows and its content is never proposed. Per-layer answers (card, button, has text, heading, a screen's header band) are remembered for one pass (`facts.rs`). A layer keeps its name when it is set, not a default, or (text) its own content. `detect_default_layer_names` is the `default-layer-name` Info finding (`FixProperty::Name`, suggested = the rules' name, computed over the whole page with instances expanded so it equals what `rename_layers` applies; without a suggestion the finding points to a hand-written name or `rename_layers` mode `ai`); it runs in MCP `lint_document`, not in `detect_all`, so generation pre-validation is unchanged. Editor side: `de-editor-core/src/rename_layers.rs` (preview `editor_ui.rename_layers`, rows tick / inline edit, apply = one `Batch` of `SetNodeName`, i.e. one undo step and names only) and `rename_layers/ai.rs` (layer briefs, prompt, `{id: name}` reply parser); widget `rename_layers_panel.rs` + `rename_layers_flow.rs`; opened from the layer context menu, Edit ▸ Rename layers… and Cmd+Shift+R; the desktop (`rename_layers_host.rs`) asks the selected chat model in the background and merges its names into untouched rows, keeping the rules' names when no model is set or it fails. MCP: `rename_layers { nodeIds, mode: rules|ai, dryRun, names }` (ai without `names` returns the briefs to the calling agent).

Linked instances (#365): `instantiate_component`, `batch_design` `K()`, the 37 `insert_<kit>` tools and the Components-panel insert all insert a `ref` (`EditorCommand::Instance(InstanceCommand::Insert)` / `InstantiateKitComponent`); `detach: true` keeps the old deep copy (`InstanceCommand::Copy`, `copy_kit_component`). A kit component's first linked use installs its template as a `reusable`, registered master on the hidden `Components` page, laid out left to right, with its kit variables, in the same undo step as the insert (`de-editor-core/src/kit_master.rs`). Ids stay verbatim unless one is taken or holds the `descendants` path separator (the starter kit's `kit/…`); then the master gets fresh ids and `editor_ui.kit_masters` (`editorMeta.kitMasters`, part of the history snapshot so undo and batch rollback restore it, cleared on document replace) records it. `K()` overrides keep kit-template keys and are mapped onto the master: `label` / `text` → the first text's `content`, `descendants` entries by id, other root keys → `descendants[<master root>]`. The read-only checks (cycle refusal, swap, detach preview, `list_instances`, override targets) are `InstanceView` (`instance_view.rs`) over document + registry + one page, so MCP snapshots need no `EditorState` clone; detach keeps the instance's id on the root (panel too). Root placement and the live follow skip the `Components` page.

Component properties (#367): a master frame declares `componentProperties` (jian `component_props.rs`: `text` → a text's `content`, `boolean` → `visible`, `instance` → a nested instance's `ref` with `preferred` ids, `color` → a solid `fill`, `#hex` or `$variable`; a binding field `props.<name>` exposes a nested instance's own property) and an instance sets `props` by name. `de-editor-core/src/component_props/` folds `props` into `descendants` patches right before an instance expands (`fold_props_into_descendants`, called by `expand_ref`, `materialize_instance` and the inspector merge), so nothing else needs a second override path; an explicit `descendants` entry wins field by field, a wrong-typed value is ignored, and a patch's `ref` / `props` land on a nested instance itself (`instance_descendants::patch_nested_instance_root`). Writes are `EditorCommand::ComponentProperty` (`Upsert` incl. rename, `Remove`, `SetInstanceProps`), one undo step each and planned against the document first (`PropertyUpsert::plan`, `ComponentPropertyCommand::check`), so MCP returns the core's `PropsError` text, which names the allowed `name (type)` pairs. Rename rewrites every instance's key on every page and outer `props.<old>` exposures; remove turns each instance's value into a `descendants` override it does not already have; a binding whose node left the master is reported `unbound` (`PropertySummary`). A new property without a default takes its first bound node's value; a given default is written into the bound nodes. MCP: `get_component` `properties`, `list_components` `|name:type,…`, `batch_design` `I()` / `U()` and `update_node` `data.props` (merged; `null` clears; a program mentioning `"props"` runs on the snapshot simulator), and `batch_design` retargets an inserted master's `bind` node ids like `descendants` keys. Panel (`property_panel_component_props.rs`, rows inside the component block): an instance's inputs above its buttons (text / colour field, checkbox, a button stepping through the preferred components), a master's rename field + remove per property, and "… property" offers on a node inside a master (`EditorState::panel_properties`, `PropertyFocus::ComponentProp`, committed outside the instance-write redirect).

Component slots (#376): a property of type `slot` binds one frame of the master (`{"type":"slot","bind":[{"node":<frame>,"field":"children"}]}`; the schema keeps both words as `Other`, so `SLOT_TYPE` / `SLOT_FIELD` live in `component_props/slots.rs`). The frame's own children are the default content and its `slot` list names the preferred components; an instance's content is `descendants[<frame>].children`, so render, export and detach need nothing extra, and `slots` never appears in a file. A master exposes a nested instance's slot with `props.<name>` (key `nested/<frame>`). Reads go through `PropsContext::{slot, slots, instance_slot}` (path `slotName` or `nestedId/slotName`), writes through `ComponentPropertyCommand::Slot(SlotWrite { edit: Fill | Insert | Reset })` (`slots_write.rs`: planned first; refuses unknown names, a slot whose frame an override replaced (`SlotHidden`), a component inside itself, taken ids and content past the nesting limit; the first insert replaces the default, `[]` is an empty slot, reset removes the content and the overrides of what was in it). A `slot` list on a frame no property binds stays plain data. MCP (`de-mcp/src/batch_program_slots.rs`): `slots:{name:[nodes]}` on an instance in `I` / `C` / `R` / `K` / `U` and `update_node`, `I("instanceId/slotName", …)`, `get_component` `slots`; a tool that cannot resolve names, and a node that is no instance, refuse `slots`. An inserted instance is filled while the line still holds it (`fill_in_hand`, `PropsContext::fill_slot`), so it lands with its content in one command; only a line that brings a component of its own writes its slots after. A slot named like another node's id is refused on the `I` path. A line that fills slots applies whole or not at all, also under best effort (a failing one replays the program's earlier commands, so no line copies the document). `lint_document` reports components outside the preferred list as `slot-content` Info. Panel: `property_panel_slots.rs` (rows under the property rows; the add list is the shared popover, `InteractionMenuTarget::SlotContent { slot, page }`, in pages of 12 rows; its choices follow every component, so they are looked up only while it is open). Canvas: an instance dragged over a slot frame of another instance drops into it (`EditorState::slot_drop_frames`, `DragDropTarget::Slot`, indexed in `drag_flow_index.rs`; shown only where the drop would be accepted). Only the slots of instances in the page tree take a drop, not those of an instance that is itself slot content (nor of a master's nested instance, unless the master exposes them): fill these through the outer instance (panel, MCP). `CanvasDropCache` keeps the index for the gesture: the host lets it `follow` its own translations and clears it when the scene is rebuilt; an instance's slots are looked up when the dragged one first comes over it.

Component variants (#368): a component set is a frame with `componentSet` (jian `component_set.rs`: `axes` in written order, each with its values, plus per-axis `default`; the first value otherwise) holding its variant masters, `reusable` frames with `variantValues` (an axis a master leaves out matches any value). An instance records `variant` and keeps `ref` on the variant master it shows, so every reader that only follows `ref` (codegen, exports, detach, properties) sees the right master; a `ref` naming the set (pen.dev's form, or an agent's insert) is rewritten to the master on insert (`component_set::normalize_inserted`), on open (`normalize_set_refs` in `EditorState::from_opened_document`) and picked by the render resolver when met unrewritten (`ref_resolve`). A combination with no master shows the nearest one: most matching axes, then the earlier axes in axis order, then set order (`component_set/pick.rs`), reported as a fallback. Writes are `EditorCommand::ComponentSet` (`ComponentSetCommand`: Create with axes inferred from `key=value` master names, else from `values`, else one `variant` axis of the masters' names, laid out as a grid; AddVariant (a copy of `from` whose property bindings follow the copy's ids), AddAxis, RenameAxis, RenameValue, RemoveValue (its variants go, its instances move to the default), SetInstanceVariant), one undo step each, checked first so MCP returns the core's `VariantError` text naming the allowed axes / values. A switch keeps `props` and every `descendants` override whose target exists in the new variant under the same id or the same layer-name path (`component_set/switch.rs`), the root override follows the new master, and the rest are dropped and reported (`VariantReport::warnings`; the panel raises it as a Warn toast through `editor_ui.pending_variant_report`). The shadcn kit's six buttons install as one `Button` set, `variant` × `size` (sm / md / lg derived from the kit templates, which stay the `md` variants under their own ids, each with a `label` property; `kit_sets.rs`, `kit_master_set.rs`); `K()`'s `variant` override picks another variant, a document holding the older single master keeps using it, and the Components tab shows the set as one card. MCP (`de-mcp/src/component_set_tools.rs`): `create_component_set`, `add_variant`, `add_variant_axis`, `rename_variant_axis`, `rename_variant_value`, `remove_variant_value`, `set_instance_variant`; `list_components` lists sets under `sets` (their variant masters are not counted as components), `get_component` on a set returns its axes and variants and on a variant its `set`; `batch_design` `I()` / `U()` (a program mentioning `"variant"` runs on the simulator, fallbacks come back as `warnings`), `update_node` `data.variant` and `instantiate_component {component_id: <set>, variant}` take variants. Panel (`property_panel_variants.rs`, rows above the property rows): an instance's dropdown per axis (the shared Interactions popover, `InteractionMenuTarget::VariantAxis`) and a nearest-variant note; a variant master's value fields (`PropertyFocus::VariantText`, renamed across the set) and Add variant; a set's axis-name fields, Add variant and Add axis; Combine as variants on two or more masters outside any set (also on a multi-selection). pen.dev `variants` nodes import as sets (`de-pen-loader/src/pen_dev/variants.rs`). `.fig` variant sets import as sets (#419, below).
Figma component properties (#419): a `.fig` import keeps text / boolean / instance-swap properties and variant sets as `componentProperties`, `props` and `componentSet` (`de-figma/src/component_links/`). Conversion still expands every instance into a frame; `ComponentLinks` (in `ConversionContext`) records the Figma layer behind each `fig_N`, and `link_pages` then turns an expanded instance of a component with properties or variants back into a `ref`: `diff.rs` pairs layers by Figma guid and writes every difference from the master as `props` / `descendants`. The expanded frame is the contract, so linking never changes the look; an instance that cannot resolve to its frame stays a frame (component not on an imported page, layers that do not line up, a component inside an instance of itself). An instance with another image stays a frame together with every instance around it: a patch is JSON and would copy the image bytes per instance. `component_schema.rs` is the one reader of Figma's records (`componentPropDefs`, `componentPropAssignments`, and the bindings, which saved files keep in `parameterConsumptionMap` on the driven layer and the schema also has as `componentPropRefs`; by the names in the schema a `.fig` embeds; deleted definitions and references are skipped). Text and boolean values a file holds only as an assignment are shown too (`component_values.rs`): before the tree is built, each becomes an exact per-layer entry under a private key of the instance, through `propRefValue` into nested instances; an override of the layer itself wins. The entries stay out of `symbolOverrides` because `instance.rs` guesses layers from the number and order of those. A frame with `isStateGroup` or a `VARIANT` definition is a variant set (values from `variantPropSpecs`, else the `axis=value, …` name), its top-left member the default. A hidden layer a boolean property drives stays as `visible: false` with `constraints`, so neither the layout engine nor the loader's repair counts it. In the flow of an auto-layout parent that would show it over its siblings once switched on, and without `constraints` it would keep its space while hidden: there the property is left out, or the instance that hides the layer stays a frame. Whole-page export bounds do count hidden layers. Losses are one import warning per component and reason (`report.rs`). Clipboard paste keeps frames.
Copies → instances (#369): `de_editor_core::repeated_structures` fingerprints every frame subtree in scope (FNV-64 over a structural projection: kinds, child order, layout, sizing modes, paint and text style by value; ids, names, x / y, text content, image sources, visibility, lock and `events` left out) and groups frames sharing one (`find_repeated_structures`; the largest unit claims first, a smaller group keeps only members outside claimed units; masters, their content, instance content, the Components page, frames holding a master and `ref` targets are never members). `plan_conversion` is read only: the master source (`masterFrom`, else the first) becomes a reusable master on the Components page (fresh root id, the source's inner ids) or in place; every member becomes a `ref` that keeps its id, name, position and links, with differences as `descendants` patches (`null` clears a field the master sets); each instance is materialized again and compared with the frame it replaces, so a member whose structure differs, whose instance would not reproduce it, or whose inner nodes something names (from elsewhere, or from inside the copy itself: an instance's content renders under `instance__child` ids, so a self-link would land on the master) is skipped with the first difference, never merged. `EditorCommand::ConvertToInstances` re-plans against the live document and applies as one undo step. Surfaces: MCP `find_repeated_structures` / `convert_to_instances` (`de-mcp/src/repeated_structures_tools.rs`, `dryRun`), an `info` `repeated-structure` finding in `lint_document` only (not `detect_all`, so the orchestrator never auto-applies it), and the layer menu's "Component from copies" (`EditorState::similar_layer_ids`, cached per document generation / revision / page / selection; the outcome, including copies left out, is a toast). The layer menu keeps its 168 px unless a row's label needs more at the chrome font's real metrics (#435: `LayerContextMenu::required_width` measures through `text_metrics::measure_chrome`; `measured_rect` measures the labels into the shared `label_widths` cache (below), filled by paint and by the native host's measure-only backend when it opens, hovers or presses the menu (`measured_layer_context_menu`), so the backend-less `rect` / `hit` read the painted width even before the first redraw). Measured (`de-render-export/src/convert_instances_tests.rs`): a 30-row hand-built table renders byte-identical and its document shrinks 39,471 → 10,634 bytes.

pen.dev shader paints (#163): a `.pen` `shader` fill / effect names a WebGL 1.0 GLSL file next to the document. The import (`de-pen-loader/src/pen_dev/shader.rs`) reads it once, translates it to SkSL by rewriting the token stream (`pen_dev/glsl{,_lex,_bindings}.rs`: `main` + `gl_FragColor` → `half4 main(float2)`, `gl_FragCoord` flipped to GL's bottom-left origin, `@resolution` / `@time` / `@mouse` → `size` / `time` / `mouse`, a colour `vec3` bound as a `float4` hex uniform read through `.rgb`, `texture2D` → child `.eval`, `pencil:object` / `pencil:background` → the `object` / `background` children in fills and effects, `@sdf` samplers → `@sdf` children read through `pen_sdf` (gradient y flipped to GL), image files → image children with `textureSize` from an `@internal` `pen_size_<child>` uniform; every effect declares `object`, so it replaces the node as on pen.dev; #165) and, with the `sksl-check` feature (default; off in the CanvasKit web build and the CLI), drops a program Skia will not compile. A preprocessor runs first (`pen_dev/glsl_preprocess.rs`: `#if` / `#ifdef` / `#elif` / `#else`, object- and function-like `#define`, `#undef`, `#error`; #165), `discard` returns transparent (from a helper through a `pen_Discard` flag), and the other WebGL 1.0 built-ins map to their fragment values. `int` / `ivec` uniforms stay SkSL ints (native binds them rounded through `shader_children::set_uniform`, CanvasKit casts floats); a `bool` becomes an `int` read through `bool()` with `@bool` added to its doc comment, which the panel shows as a checkbox (`UniformKind::Bool`, `ToggleShaderUniform`). A `$variable` uniform stays a reference (`"u_x": "$name"`) that `variables_resolve/shader_uniforms.rs` resolves per theme like fill colours (the panel shows the resolved value); a chain or a kind mismatch is resolved once and reported as `shader uniform variable (fixed value)`. Missing values take the GLSL `@default`. Failures are dropped and reported (`shader fill (GLSL file missing | unsupported GLSL | unsupported texture | SkSL compile failed)`).

### Per-NodeKind section filtering

`SectionCapabilities::for_kind(NodeKind)` returns which sections paint for the current selection (Frame omits Stroke, Text omits Effects/Export, etc.). The returned `VisibleSections` is threaded through every paint routine _and_ both layout walkers so hidden sections cause subsequent rects to shift up by the right amount.

### File split

The panel is a `property_panel_*.rs` family in `de-editor-ui/src/widgets/` (plus the `property_panel/`, `property_panel_snapshot/`, and `property_panel_tests/` directories) — one file per section or concern, all under the 800-line ceiling. The load-bearing entries:

- `property_panel.rs` — `PropertyPanel`, snapshot, `SectionCapabilities`, hit-test entry points.
- `property_panel_sections.rs` — section paint routines + `PropertyLabels` + `EditContext`.
- `property_panel_inputs.rs` — shared paint helpers (label / divider / input variants), layout constants, `format_color_hex`, `to_jian_color`.
- `property_panel_layout.rs` — `VisibleSections` / `SizeFlags` / `fill_body_height` + the two layout walkers.
- `property_panel_fill.rs` (+ `_fill_body`, `_fill_image_body`, `_fill_picker`, `_fill_menu`) — fill-type label table, picker overlay, the single fill row, body variants, the `⋯` menu.
- `property_panel_section_tops.rs` — `section_tops`, the shared section origins every y-walk uses.
- `property_panel_dispatch.rs` (+ `_support`), `property_panel_commit.rs`, `property_panel_layout_ops.rs` — the **host-shared** action dispatch / draft lifecycle / layout writers; see "Shared host logic" below. These are not paint code and are called by both hosts.

Everything else (`_code*`, `_effects`, `_export`, `_stroke`, `_text`, `_typography`, `_image_*`, `_instance`, `_interactions`, `_icon`, `_compositing`, …) follows the same one-concern-per-file rule.

`PropertyLabels::for_document(doc)` resolves every section title (位置/弹性布局/尺寸/图层/填充/描边/效果/导出), the Code view title, the 创建组件 button, and the size checkboxes (填充宽/高 / 适应宽/高 / 裁剪内容) via `Document::t`, falling back to English when a key isn't in the TS locale table.

## RenderBackend trait

```rust
fill_rect / stroke_rect / draw_text / clip_rect
save / restore / translate
stroke_line / fill_round_rect / stroke_round_rect / stroke_svg_path
resize / dpi_scale
```

`stroke_svg_path` parses lucide d-strings via `skia_safe::utils::parse_path::from_svg`. PaintCap::Round + PaintJoin::Round to match lucide's stroke style.

## Native widget_host layout

`crates/de-host-native/src/widget_host.rs` is a spine (~690 lines) holding the public surface — the `WidgetHostNative` struct, `CursorHint` / `PanelResizeKind` enums, the constructor and small accessors (`set_now_ms` / `chat_focused` / `next_animation_deadline_ms`) — plus the `mod` declarations for ~130 sibling submodules under `widget_host/`. Its web twin, `de-host-web/src/widget_host.rs` (~500 lines), has the same shape. The drag-state structs are **not** declared here any more: both hosts share them from `de_editor_core::host_drag_state`.

The directory is too large to table exhaustively; the naming scheme tells you where to look:

| Pattern                                             | Contents                                                                                                                                                        |
| --------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `press.rs` + `press_ctx.rs` + `press_*_tiers.rs`     | The `apply_press` hit-test ladder — spine, per-event scratch struct, and the ordered tier bodies (see "Hit-test order")                                          |
| `input.rs` + `cursor_move_ctx.rs` + `cursor_move_*.rs` | The `apply_cursor_move` hover ladder, same spine/ctx/tier shape (native only; web's cursor path lives in `cursor_input.rs`)                                    |
| `keyboard.rs` + `keyboard_*.rs`                     | Key dispatch split by concern — caret, clipboard, delete, escape, send, IME                                                                                     |
| `*_dispatch.rs`                                     | Thin platform arms over the shared `de-editor-ui` dispatch flows (property, image panel, settings, font picker)                                                 |
| `paint.rs`, `paint_pan_cache.rs`, `scene_state.rs`  | The composition pass and its caches                                                                                                                             |
| `host_lifecycle.rs`, `host_requests.rs`             | Host boot / teardown and outbound request plumbing carved off the spine                                                                                         |
| `geometry.rs`, `overlay_rects.rs`, `helpers.rs`     | Thin forwarders to the shared geometry in `de-editor-ui` plus the few genuinely platform-specific rects                                                          |
| `*_tests.rs` / `*_tests/`                           | Per-concern test siblings; a directory means the tests themselves outgrew the cap                                                                               |

`NativeFrameBackend` (the `RenderBackend` impl over `NativeBackend` + `&Canvas`) moved out of `widget_host/` — it lives in `de-host-native/src/backend/frame_backend.rs` alongside `frame_offscreen.rs` and the `skia/` split.

### The three input ladders

`apply_cursor_move` (native) and both hosts' `apply_press` used to be single 900–1150 line methods. Each is now a short spine that calls `Option`-returning tier helpers in ascending priority order, with per-event scratch state in a `PressCtx` / `CursorMoveCtx` struct instead of a long argument list. A tier returning `Some(consumed)` ends the event; `None` falls through to the next tier.

**The call order in the spine *is* the behaviour.** The decomposition was verified mechanically — every tier body is byte-identical to its original line range and the spines invoke tiers in strictly ascending original order — so reordering a call is a behaviour change, not a refactor. Read "Hit-test order" below before touching either spine.

All struct fields and intra-module helpers are scoped `pub(in crate::widget_host)` so submodule `impl` blocks can reach them while the public surface stays minimal.

### Keyboard shortcuts

Native (`design-editor`) + web (`shell-web`) both dispatch the following P1 keyboard shortcuts through `WidgetHostNative` / `WidgetHost` methods. The desktop runner reads modifier state from `WindowEvent::ModifiersChanged` (`zoom_modifier` = Cmd/Ctrl, `shift_modifier` = Shift); the web shell reads `evt.meta_key() || evt.ctrl_key()` and `evt.shift_key()` from `KeyboardEvent`.

| Key                       | Method                | Behaviour (TS parity: `use-edit-shortcuts.ts` + `use-clipboard-shortcuts.ts`)                                                      |
| ------------------------- | --------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| `Backspace`               | `apply_backspace`     | Pops a char when an input is focused; else `delete_selected()`.                                                                    |
| `Delete`                  | `apply_delete`        | `delete_selected()` regardless of which non-text overlay is open.                                                                  |
| `Cmd/Ctrl+D`              | `apply_duplicate`     | `duplicate_selected(&mut next_node_id, 10.0)` and selects the clone.                                                               |
| `ArrowUp/Down/Left/Right` | `apply_nudge(dx, dy)` | Translates selection by 1 doc px, or 10 with `Shift`.                                                                              |
| `[`                       | `apply_reorder(Down)` | Swap with previous sibling (back in z-order).                                                                                      |
| `]`                       | `apply_reorder(Up)`   | Swap with next sibling (forward in z-order).                                                                                       |
| `Shift+H` / `Shift+V`     | `apply_flip` (web: `apply_flip_shortcut`) | `flip_selection`: toggle `flip_x` / `flip_y` on every editable selected node, one undo step. Matched before the bare-letter tool router. |
| `Escape`                  | `apply_escape`        | One layer per press, in priority order: property-focus → locale picker → shape picker → fill-type picker → fill `⋯` menu → chat focus → selection. |
| `Enter`                   | `apply_send`          | Commits property edit or sends chat.                                                                                               |
| `Cmd/Ctrl+[` / `]` (Preview) | `preview_history_step` | Back / forward through the preview's browsing history (#153); the mouse Back / Forward buttons do the same. Bare `[` / `]` stay z-order reorder. |

The shared implementation of these lives in `de_editor_core::host_keyboard_transitions` + `host_escape_transitions`; the host `keyboard*.rs` files are the platform arms.

Desktop only (#395): Cmd/Ctrl+K, Cmd/Ctrl+/ (command palette) and Cmd/Ctrl+F (Find layers) go through `WidgetHostNative::apply_toggle_command_palette`; while the palette is open `de-host-desktop/src/keyboard_palette.rs` takes every key before the table above (macOS also binds Cmd+K / Cmd+F as View / Edit menu items). See "Command palette and find layers" below.

### Browsing the preview (#153)

A routed (APP MODE) preview browses like a website. `de-preview-core/src/browse.rs` keeps browser-style history over every committed screen switch (whatever verb caused it), the address (page title + route), the clickable under the pointer (pointer cursor, derived hover / pressed state) and section links: a `scroll_to` aimed at the page itself becomes a `PageScrollRequest` the host applies to its device-frame scroll or Canvas pan. The browser bar widget is `de-editor-ui/src/widgets/preview_browser_bar.rs` (under the device switcher; the screen pills sit below it); its paint / press / hover / release flow, the cursor and the scroll / pan math are host-shared in `de-preview-core/src/browse_chrome.rs`, and the host arms are `widget_host/preview_browser.rs` in both hosts. Preview entry's auto-wire also runs `de_orchestrator::wire_screen_navigation::wire_web_nav_links` (header / footer links → pages or same-page sections), desktop only like the rest of auto-wire.

Entry and site (#223): Preview opens on the top-level board holding the selection (an instance child resolves to its instance's board), else the top-left-most screen-like board (`de_editor_core::preview_screen_set::preview_entry_root`; every host passes it to `PreviewSession::enter_with_host_motion_preference`, MCP `capture_preview` takes `entryNodeId`). In APP MODE that board is re-rooted as the entry (`session_entry::reroot_projection`) so history starts there; in workbench mode it is the framed root (`present::framed_scene_root`). The routed boards are the entry's site, `preview_screen_set`: same width, instance or not (and the same `theme` for instances), sharing the entry's first-child header component, or screen-like boards of that width when it has none. Auto-wire expands instances first and runs `wire_preview_screens` on the clone, filling gaps around authored markers. Headers / footers are also found by place (first child ≤ 200 px with ≥ 2 texts, last child with ≥ 2 texts), and labels match through `de_orchestrator::label_match` (case + generic-diacritic folding, exact > word / prefix > stem or spaceless-script containment, strongest unique wins, page before section). Only the site's boards are link targets; tab bars keep the generation pass's strict first-match rule; routes are named from the board's name in any script (`screen_marker_edit::unique_route_path`, shared with the panel); with no selection an authored `/` frame is the entry. No new rule reads a name's language (the older English surface words still apply alongside). The web host has no auto-wire: there the selection only picks the framed root or an authored screen as entry. The Interactions section's "+" offers Mark as screen on an unmarked top-level frame; a marked one shows its route plus Set as start screen / Remove screen (`screen_marker_edit`, MCP `set_screen`).

### Pointer motion, Present and slide transitions (#155 #157 #158)

- **Pointer motion (#155):** `animations` triggers are `mount` / `inView` / `hover` / `tap` (jian `MotionTrigger`, kemalcalak/jian#10). `de-preview-core/src/motion_pointer.rs` plays a hover / tap animation forward while the pointer is over / pressing the node or a descendant and back on leave / release (from wherever it is), synced after each pointer event and on paint. `width` / `height` are motion properties: motion tracks for them (`PreviewAnimationState::start_motion`) interpolate continuously and invalidate `PaintOnly` (the painted box resizes; children keep their layout), unlike the action layer's discrete relayout. HTML export plays pointer animations on `:hover` / `:active`.
- **Animations through HTML and decks (#245):** the HTML importer turns two-stop `@keyframes` over opacity / transform into `mount` animations (`de-html/src/mapper_motion.rs`; a `transform-origin` scale becomes scale plus a centre-shift translate, because nodes scale about their centre; CSS `infinite` is `de_util::motion::INFINITE_ITERATIONS`); anything else imports static with `motion.keyframes_static`. Present replays the arriving slide's `mount` animations (`PreviewSession::replay_board_mount_animations`, called by both hosts' slideshow step). Deck exports read motion off the document (`de-host-services/src/deck_motion.rs`): the slideshow HTML wraps each animated node in a `data-de-motion-node` box animated under `.slide.is-current` (opacity / translate / scale / rotation only), the PPTX writes entrance effects (`export_pptx/motion.rs`, preset table there).
- **Present (#157):** Cmd/Ctrl+Enter (`toggle_present`, `widget_host/preview_present.rs` on both hosts; macOS View ▸ Present; File menu ▸ Present on every host, chord spelled per platform by `file_menu_paint::platform_chord`) sets `preview.present`, so `slideshow_for_document` presents the active page's top-level frames whatever the scenario; the same chord leaves.
- **Slide transitions (#158):** `slideTransition` (none / fade / slide / push, duration, easing) on a slide's node base. A step starts a `SlideTransitionRun` (`de-editor-core/src/slide_transition.rs`: the arriving slide's on next, the left slide's mirrored on previous); `PreviewSession::paint_slide_transition` (`de-preview-core/src/slide_paint.rs`) paints both slides fitted like the slideshow camera. Authored in the Slides panel's Transition row (selected slides, else the deck; one undo step), whose label line carries a duration stepper (#190, `SlidesPanelTarget::TransitionDuration`, `step_slides_transition_duration`: 100 ms steps, 100 ms – 5 s, shown while every target shares one kind other than none), and over MCP (`set_slide_transition`). The deck exports play it (#245): the slideshow HTML's player runs the same layers in the browser, the PPTX writes `p:fade` / `p:cover` / `p:push` at the nearest PowerPoint speed.

## Desktop binary (`design-editor/`)

`crates/design-editor/src/main.rs` is the production desktop entry. It owns the winit `ApplicationHandler`, opens a GL window via `SharedSkiaContext::new_desktop`, and dispatches every `WindowEvent` onto `WidgetHostNative::apply_*`. Behaviour:

- DPI scale via `canvas.scale((dpi, dpi))` per frame (preceded by `reset_matrix()` so it doesn't compound)
- LOGICAL viewport sizes (physical / dpi)
- Cursor position cached on `CursorMoved`, dispatched on `MouseInput`
- Wheel and trackpad both route through `de_editor_core::host_wheel_routing` (#303, Figma's mapping): no modifier pans (Shift = horizontal), Cmd/Ctrl zooms; `LineDelta` becomes pixels first (`line_delta_px`: Windows reads the system lines per notch, 100 px at the default 3; macOS 40 px per line). `PinchGesture` zooms
- Cursor flips to `EwResize` when over a panel-resize gutter (`host.panel_resize_hover`)
- `WaitUntil(host.next_animation_deadline_ms())` pumps the caret-blink redraw

Native font path bypasses jian-skia's `textlayout` (which builds a fresh `FontCollection` per call → 605ms chrome frame): `NativeBackend` caches a Roboto Typeface + per-codepoint system fonts (resolved via `FontMgr::match_family_style_character`, cached per `i32`) so multi-script chrome (한국어 / हिन्दी / ไทย / Tiếng Việt) renders against the right font. `draw_text` paints each run as the per-segment glyph blobs `FontResolver::shape_run` caches (kerned, #197).

Run: `cargo run -p design-editor --release`.

## Hit-test order

**This section is the canonical statement of the ladder** — the tier modules point back here by name. Hit-test runs in REVERSE paint order so the topmost overlay always wins, and each spine's call order encodes it literally.

`apply_press` (native `widget_host/press.rs`) — the prelude first blur-commits an in-flight layer rename and text edit, with one exception: a press *inside* the edited text node places the caret instead of committing (TS textarea parity). Then:

1. `press_topmost_overlay_tiers` — modals, floating panels, context menus
2. commit-on-blur for property-panel inputs + the variable-row inline editor, then resolve Git-panel / chat-model-picker ownership (the floating Git panel paints over the right rail, so every rail tier below skips a click inside its rect)
3. `press_menu_modal_tiers` — shape picker; file / export / figma modals; import + locale dropdowns
4. `press_rail_overlay_tiers` — image-fill popover, StatusBar, resize gutter, the model-picker slice over the floating chrome
5. `press_chrome_tier` — the floating chrome (file pill + canvas action group) and its blank-press padding
6. `press_preview_tier` — Preview (Play) mode swallows everything below
7. `press_property_overlay_tiers` → `press_panel_dispatch_tiers` → `press_property_panel_tier`
8. `press_git_and_chat_tiers`
9. `press_toolbar_tiers`
10. `press_layer_and_click_tiers` — LayerPanel rows / Page rows + chat-defocus
11. `press_canvas_tier` → `press_canvas_select_tier` — empty-canvas press clears selection (collapsing the right rail) and starts the pan / marquee drag

Web's `apply_press` runs the same order with two extra tiers split out (`press_import_locale_tiers`, `press_variables_tiers`, `press_font_and_picker_tiers`) because its overlay set differs; the relative priority is identical.

`apply_cursor_move` (native `widget_host/input.rs`) runs its own 10-tier ladder: modals → floating panels → a live rail-resize drag → in-flight property/text/crop/node/pen drags (pointer capture) → menus + Git panel → property-panel popovers → StatusBar/align/model-picker → floating chrome → the left rail's slides tab → the single-shot chat probe (deliberately non-consuming, so the late drags still run) → late pointer-capture drags → base hover. The rail resize sits with the early pointer-capture drags rather than the late ones because its pointer travels back *over* the rail it is resizing, where the slides-tab hover tier would otherwise claim the move — which is exactly why the left rail could once be dragged wider but never narrower. It keeps one owned `PropertyPanel` snapshot per event in `CursorMoveCtx::property_panel_probe` so the expensive snapshot/i18n work happens at most once.

### Coordinate invariant

There is no title bar (#30), and since editor v3 (#86) the canvas is **full-bleed**: outside the workspace dock `canvas_region` is the whole window and never changes when a panel opens, so artboards stay put. Everything floats over it: the window controls and file pill top-left, the action group top-right, the tool rail on the left edge, its first button the panel toggle (while the panel is open the toggle is the close button ending its tab row, and the rail stands level with the card beside it), the zoom pill bottom-right, the left card (`layer_panel_rect` = `floating_panels::left_card_rect`) and the properties card. The card is only as tall as its content (#402): `property_panel_rect` = `right_card_rect` is its **slot**, from under the action pill to just above the zoom pill, which the panel's layout, its scrolling and the fit math use, so a selection never moves an artboard; `properties_card::right_card_surface` is the card as drawn, and what lies below it is the canvas's. Ask `over_right_card` / `PropertyPanel::covers` (the card, plus an open menu that hangs past it) whether the panel takes a point, never `slot.contains`. `over_canvas` excludes the cards and the toggle (`over_floating_card`), so no press, hover, wheel or drop reaches the canvas through them. The rest of the chrome (file pill, action group, toggle, tool rail, zoom pill) is `over_floating_chrome`; the shader `mouse` uniform reads the pointer only when it is over the canvas, off both, and off the host's chat rect (#141). A press on the canvas's top band where no chrome or node sits drags the window (`WidgetHostNative::editor_window_drag_at`).

The left card opens and closes with a 220 ms ease-out (`EditorUiState::toggle_panel_animated`, used by the toggle, ⌘\ and File ▸ Show / Hide panel). `sidebar_open` flips at once; the hosts tick `panel_motion` once per paint and every rect reads `panel_reveal`, so paint and hit-test agree mid-motion. While it runs the chat is the composer pill travelling between the bottom-centre spot and the card's composer slot (`pinned_chat` → `composer_pill`); it pins into the card once the card lands. A direct write to `sidebar_open` stays instant.

The panel is shut on a fresh profile; whether it is open and how wide is saved in `ui.json` and carried over a new or opened document (`preserve_app_preferences`). The rail's tab row (Agent · Layers · Components · Images · Slides; glyphs, only the active tab reads its name, and not even that one when the panel is too narrow) picks what fills `rail_body_rect`; `slides_panel_flow::body_tab` is the one answer, and the layer tree only takes input while Layers is on show (`layers_tab_active`). Components is the UIKit browser (`component_browser_panel.rs`, rail mode only — Cmd+Shift+K opens the tab with its search focused). Images (`images_tab.rs`, core `document_images.rs`) lists the page's image nodes; a thumbnail selects and frames its node, and Search / Generate open the property panel's image popovers on the selected image node, or on a placeholder inserted for them — there is no second search pipeline.


Every input path that reasons about the canvas region MUST derive its rects from `canvas_region(…)`, and every path that reasons about a panel from `layer_panel_rect` / `property_panel_rect`. Never reuse `layer_panel_width` / `property_panel_width` as an edge for hit-test — the cards are inset and slide. Sites that proved this rule by violating it: `over_canvas`, `apply_wheel` cursor offset, toolbar hit rect in `apply_press` / `apply_click`. Web `apply_wheel` zoom anchor + `toolbar_rect()` follow the same rule.

The invariant now has **one implementation**: `de-editor-ui/src/widgets/host_canvas_geometry.rs` owns `canvas_origin` / `canvas_region` / `canvas_rect` / `over_canvas` / `canvas_doc_point[_unclamped]` / `canvas_centre_doc_point` / `layer_panel_rect` / `left_rail_rect` / `property_panel_rect` / `chrome_layout` / `chrome_hit_at` / `window_drag_band_at` / `toolbar_rect*` / `status_bar_rect` / `marquee_rect` / `path_anchor_hit`, and each host's `widget_host/geometry.rs` is a thin forwarder. Both hosts previously carried byte-identical copies of this math — exactly the drift the invariant exists to prevent. Sixteen inline screen-to-doc conversions were routed through the shared helper as part of the same pass; do not add a seventeenth by hand.

## Settings modal (`Cmd+,`)

`agent_settings_panel.rs` + its page modules render one window (900×700 in Compact, 960×760 in Comfortable, shrunk to fit), opened from the File menu, Home or `Cmd+,`. The sidebar lists the pages and ends with the version and what the release check last said. A page is titles over borderless rows separated by hairlines (`agent_settings_rows.rs`: one or two lines, label left, control right); the controls are `agent_settings_controls.rs` (segments, select, number field, buttons, switch), each with one rect function that paint and hit-test share. The body scrolls; the window paints last, over `window_scrim`, so it covers every other widget. An open list of the page (Language, Add server) is an overlay: it takes the press first, and Escape closes it before the window.

- **General** (`agent_settings_general.rs`): one table, `SECTIONS`, lays out Interface (Appearance, with "System" where the host learns it: macOS and Windows; Language, Density, Animations), Canvas (wheel zoom, its direction, arrow-key steps, Pencil smoothing #88, Live pages), Agent (chat text size, cursor look, size and name, Ask before destructive agent actions #398) and Application (Auto-update, Experimental, Memory #456). The small preferences live in `editor_ui.prefs` (`de-editor-core/src/editor_prefs.rs`), saved in `ui.json`: the desktop's `wheel_zoom` and `apply_arrow_*` read them, `AgentCursorLook` the canvas cursor, `scene_state.rs`, `panel_motion.rs` and the generation overlay (`agent_indicators::settle_reveals`, `AgentCursorLook::still`) the animation switch, `ai_chat_text_size.rs` the chat text size (entered with the density by `AIChatPlaceholder::density_scope`), `follow_system_theme` the system theme. The Auto-update row carries Check now, or **Update** once a newer release is known (desktop only); it opens the in-app update modal (#111, `update_modal.rs`, state `editor_ui_state/update_state.rs`), which the desktop host drives through `update_install.rs` (download with progress, SHA-256 check against `SHA256SUMS.txt`, stage) and `update_install_platform.rs` (macOS bundle swap / Windows silent NSIS / Linux binary rename from `design-editor-linux-x86_64.tar.gz`, #51, then relaunch).
- **Agents** (#26) — a list on the left and the selected entry's detail on the right (`agent_settings_agents.rs` spine; `_agents_list`, `_api_detail` + `_api_preset_menu`, `_cli_detail`, `_acp_detail`, shared `_detail_chrome`). The list: API providers (saved ones plus the featured presets not set up yet) closed by "Add custom endpoint", then the agents on this machine (CLI agents, ACP agents) closed by "Add ACP agent"; the web build lists API providers only. Selection is `AgentSettings::agents_selected` (by id; read it through `resolved_agents_entry`). API detail: API format, base URL, masked key with a reveal eye, a model checklist fed by the catalog (free text when the endpoint cannot list models), Fetch models / Save. CLI detail: probe status with Check again, the agent's discovered models as a checklist whose unticked ids persist as `cli_hidden_models` and leave the chat picker, Connect / Disconnect. ACP detail: preset + connection segments, command/args or URL, install hint, environment. Host tests press controls through `AgentSettingsPanel::point_for_hit` rather than copied coordinates.
- **MCP** — the editor's own server (switch, endpoint with copy, port), the agents that can use this canvas (Set up / Remove, an expandable manual snippet), and the servers the built-in agent can use (next section).
- **Images** — the photo search credentials (folded away until asked for) and the image generation profiles.
- **Fonts** — missing, downloaded and imported families.
- **Shortcuts** — every command of the palette's catalogue that has a chord, by group; read only.

While Settings is open, keys, menu items and dropped files do not reach what it covers: `de-host-desktop/src/keyboard_over_settings.rs` is the one allow list, and a new `MenuAction` has to be placed in it.

### Servers the built-in agent can use (#402)

The list is `AgentSettings::agent_mcp_servers` (`de-editor-core/src/agent_mcp_servers.rs`: config, `mcpServers` JSON in and out, presets, the page's actions); it is an app setting in `settings.json`, never part of a document. A server is added off, and one with an empty header value cannot be turned on (an empty env value may be meant). Env and header values are secrets: the JSON editor (the source editor over Settings, `SourceTarget::McpServers`) shows a mask and keeps the stored value where the mask stays and the command with its arguments, or the URL, is the same; one whose command, arguments, any env value or URL changed starts off again, `Debug` is redacted, and errors are typed without them. Do not add a log or an error text that carries one; `args` and the URL are shown as written.

The client is `de-host-services/src/agent_mcp/`: `AgentMcpRuntime` keeps one tokio task per server that is on (stdio in a process group of its own, or streamable HTTP without redirects), with a limit on every wait and size (`limits.rs`). The desktop (`agent_mcp_host.rs`) reconciles it with the settings after each event, never waits for it, and shuts it down on quit and before an update restarts the app. A turn of the built-in agent (chat, design, sub-agents) takes a snapshot, `AgentMcpTools::extend`, which adds the ready servers' tools as `mcp__<server>__<tool>`. They run on the turn's worker thread: every tool first asks the pump for permission under its own name (`DestructiveAction::ExternalTool`, so "Ask before destructive agent actions" covers it whatever its server says about reading only), and `EXTERNAL_TOOL_RESULT_OP` hands the pump the result for the transcript card. Stop calls the running tool off (`notifications/cancelled`) and drops the queued ones. A server that failed is tried once more when a turn starts, without the turn waiting for it. The CLI and ACP agents read their own MCP config, not this list.

`agent_settings_i18n.rs` is a thin widget-layer adapter over the shared `de-i18n` lookup. All `settings.*` strings (`settings.tab.*` / `settings.agents.*` / `settings.mcp.*` / `settings.images.*` / `settings.system.*` / `settings.provider.*`) live directly in every one of the 15 canonical locale tables.

### Settings input editing

`SettingsFocus` (the MCP port, an arrow-key step, the provider and image fields) is to settings inputs what `PropertyFocus` is to property-panel inputs. Click on the port field → `AgentSettingsHit::FocusMcpPort` → `agent_settings.focus = Some(McpPort)` + `EditorUiState.settings_input: TextInputState` seeded from current port. `apply_text` / `apply_backspace` / caret movement / select-all route through the shared text-input state FIRST (swallowing every keystroke so non-digit chars don't leak into chat / rename / text-edit). `apply_send` commits, parsing u16 and clamping ≥1024. `apply_escape` clears focus and the shared input. Close / Outside / SelectTab / re-Focus all commit any pending draft first so a typed value isn't silently lost.

Mirrored on native (`widget_host/property_dispatch.rs::commit_settings_focus_if_any`) and web (`widget_host/keyboard.rs::commit_settings_focus`).

## Pen tool

`document/pen.rs` builds a `NodeKind::Path` with `points: Vec<Point2D>` (doc coords). State on `Document.ui`:

- `pen_in_progress: Option<NodeId>` — the path being authored (None when idle).
- `pen_cursor_doc: Option<Point2D>` — last cursor doc coord, drives the rubber-band preview from the last anchor to the cursor while authoring.
- `pending_pen_history: Option<DocumentSnapshot>` — snapshot captured BEFORE `start_pen_path` mutates the tree. Pushed onto the undo stack only when the path commits with ≥ 2 anchors; a lone-anchor (invisible) path is stripped without polluting history.

Press while `tool == Pen` calls `start_pen_path` or `add_pen_point` depending on `pen_in_progress`. Enter / Escape / tool change → `finish_pen_path`. Canvas paints the path through `node.points` as a polyline, plus a dashed preview line from `points.last()` to `pen_cursor_doc` while authoring.

## Scale tool (#394)

`Tool::Scale` (bare K; Cmd+Shift+K stays Components) scales a selection and everything in it proportionally. Core: `de_editor_core::node_scale` holds the property rules over the serialized node (one key table for every node kind and widget `states`: sizes, limits, gap / padding, radii, stroke width / dash, blur / shadow, font size, letter spacing, px line height above 4, path anchors and `d`, line `x2` / `y2`, px grid tracks, image `tileScale`; percentages, ratios, keywords, gradient geometry and image `transform` stay), `node_scale_tree` the subtree walk (descendant `x` / `y` scale, a root moves about its pivot, flow children keep `None`) and instances (the displayed master + overrides is scaled and the difference written to `descendants`: root to `descendants[ref]`, nested instances to `nested/…`; the master is untouched), `selection_scale` the validated `ScaleRequest` (per-target pivot in parent space, factor 0.01–100, typed `ScaleError` in `scale_error.rs`), `scale_with_history` (one undo step) and `EditorCommand::Scale`. Bound values: `VariableMode::KeepBound` (default) leaves `$var`s and `variableBindings` fields and lists them; `Detach` scales and unbinds. `de_editor_ui::scale_plan` turns ids + factor + anchor into a request from the layout-resolved scene (union bounds, `ScaleTarget::from_resolved`) and owns the live handle drag (`ScaleDrag`: rescales from the press-time originals, one history entry on release, restore on cancel). The properties card shows the Scale section (`property_panel_scale.rs`: W, H, factor, 3 × 3 anchor grid in `editor_ui.scale_anchor`) while the tool is active; the host commits its fields with the scene (`commit_scale_focus`). MCP `scale_nodes { nodeIds, factor | width | height, anchor, variables }` (`de-host-services/src/mcp_serve/scale_nodes_tool.rs`) builds the same request. Pixel check: `de-render-export/src/scale_pixel_tests.rs`.

## Pencil tool (#88)

`Tool::Pencil` (in the rail's Draw slot with Pen, Shift+P). A press starts `ui.pencil_stroke` (UI state only; the document is untouched during the drag), cursor moves append samples at least 1 screen px apart, and the release runs `de_editor_core::pencil_fit::fit_freehand_path` (Schneider least-squares bezier fit) at `editor_ui.pencil_smoothing.tolerance_screen_px() / zoom`, then inserts one ordinary `PenNode::Path` with `anchors` and pushes one history entry. A click without a drag inserts nothing. Escape mid-drag discards the stroke (`host_escape_transitions::escape_pencil_stroke`, after the rename / text-edit rungs and before the pen rung in both ladders, #141). Tool switch and undo / redo drop an in-flight stroke; a native wheel / pan cancel commits it. The live preview is `canvas_path_overlay::paint_pencil_preview`. Host arms: `widget_host/pencil_press.rs` in both hosts.

## Color picker (HSV)

`document/color_picker.rs` + `widgets/color_picker.rs`. State: `ColorPickerState { target (Fill|Stroke), hue, sat, val, drag (None|SvBox|HueSlider), anchor_y }`. Open via `Cmd-Shift-C` or fill/stroke swatch click. **HSV stays anchored across the RGB-rounding cycle** — dragging the hue slider rewrites only `hue` and reconstructs RGB from the cached `(hue, sat, val)`, so the saturation+value crosshair doesn't visibly snap as round-trip rounding pulls a slightly different RGB out of the same HSV.

Hit-test order on the picker: hex input row → SvBox → HueSlider → close X. Outside-click closes silently. `apply_cursor_move` reads `state.drag` to feed live SvBox / HueSlider updates.

## Layer panel right-click + drag-into-container

`widgets/layer_context_menu.rs` paints a 200×N overlay on right-click of a layer row or page tab. Rows are gated on `LayerContextTarget`:

- **Layer**: Rename / Duplicate / Delete / Group / Ungroup / Lock / Hide (most rows route to dedicated `Document::*_selected` ops; Group/Ungroup live in `document/grouping.rs`).
- **Page**: Rename / Duplicate / Delete (`document/page_mutators.rs`).

Cursor-move feeds `hovered_row` so the menu highlights the row under the cursor. Outside-click closes silently. The menu paints AFTER the layer panel and BEFORE the settings modal so it sits below modals but above everything else.

Layer-panel drag now supports **cross-parent reparenting**: a drag whose drop-target falls inside a container row (Frame / Group with `children`) reparents the dragged node under that container instead of just reordering siblings. The walker in `widgets/layer_panel_walkers.rs` returns a `DropTarget { parent, before, into_container }` triple so the commit step can call `move_into_container` vs `reorder_in_place`.

## Performance gotchas

- Native chrome paint: ~30 text draws × jian-skia textlayout's per-call `FontCollection::new()` = ~600ms/frame. Fix is the cached typeface path described above. Don't add new draw_text calls without cache awareness.
- skia canvas matrix is stateful across `with_frame` — `canvas.reset_matrix()` before applying DPI scale each frame, otherwise scale compounds.
- jian-skia's `DrawOp::Rect` / `DrawOp::Text` go through its image-cached path. `stroke_line` / `fill_round_rect` / `stroke_round_rect` / `stroke_svg_path` / `fill_svg_path` bypass jian and call skia canvas directly (necessary because jian doesn't have those DrawOp variants).

### Hot-path optimizations (v0.8.0)

- **History via VecDeque** (`document/mutators.rs`) — `pop_front` + `push_back` capped at 100 entries; the old `Vec::remove(0)` was O(n) on every commit past the cap.
- **`Document::t` returns `&'static str`** — every locale value is a string literal, so chrome paint stores `&'static str` instead of cloning a `String` per frame. `PropertyLabels` is a `Copy` struct of static slices; widget builders propagate the `'static` lifetime so no per-paint allocations happen for labels.
- **Viewport culling** (`widgets/canvas_viewport.rs`) — `paint_node` takes a `cull: Rect` (canvas region + 64 px stroke/handle margin). Leaf nodes outside the cull skip paint entirely; containers always recurse so off-screen-parent / on-screen-child still renders.
- **Redraw scheduler** (`design-editor/src/main.rs`) — `request_redraw(dirty: bool)` + a `prepare_redraw` step that skips paint when only a tracked redraw fired and no visible state changed (kills the first-click chip flicker because macOS GL swap chain didn't perfectly hide `canvas.clear(BLACK)` between same-output frames).
- **Cursor-move coalescing** — `apply_cursor_move` cached as `pending_cursor_move`, drained on `RedrawRequested` AND right before `apply_press` / `apply_release` / `apply_right_press` (so the final drag-end frame isn't dropped). Without the press-time drain a fast drag-release could fire press before the queued cursor-move and the release saw stale hover state.
- **Font cache prewarm** (`de-host-native/src/backend/skia.rs`) — `NativeBackend::new` walks `PREWARM_CJK_CODEPOINTS` (~50 chars covering every CJK glyph used in the chrome + settings modal) through `FontMgr::match_family_style_character` at startup. Without this the first cross-tab paint stutters because each unseen CJK char triggers a synchronous system font scan.

### Memory on large documents (#456)

Measure before and after any change that touches document copies or caches; the owner rule is less memory with **no** slower frame, MCP call, page switch or generation. Hand-run benchmarks on #412's document (14 pages × 100 boards × 46 rows ≈ 197k nodes, plus a component page and image fills; `DE_MEM_PAGES` / `DE_MEM_BOARDS` / `DE_MEM_ROWS` resize it):

- **Live MCP calls** — `cargo test --release -p de-host-services --test large_document_memory -- --ignored --nocapture --test-threads=1`. A counting global allocator (`tests/support/counting_alloc.rs`) gives exact heap bytes on every OS: per read tool the median latency and the heap a call adds at its peak (as % of the editor's own document heap), then a write; `undo_history_memory` follows history bytes and edit / undo time over 120 edits.
- **Live MCP latency** — `cargo test --release -p de-host-services --test live_mcp_perf -- --ignored --nocapture`. Real HTTP calls against a pumping editor: per call the wall time, UI-thread time and longest pump, the canvas scene rebuild after it, peak heap and the time per phase (`call_phases`), then a script's many one-node writes against one `batch_design` / `execute`, two clients, and writes of up to 6,000 nodes. `DE_MCP_ONLY=calls,script,parallel,large` picks sections, `DE_MCP_TOOL=save_document` one tool of `calls`, `DE_MCP_PAUSE_MS=6000` waits before each call so the kept copies are gone (a slow agent).
- **Editor session** — `cargo test --release -p de-host-native --features gl-host --lib large_doc_session -- --ignored --nocapture --test-threads=1`. Pan, pinch-zoom, nudge, undo frame times (median / p95), every page switch and the return, the process footprint, and the biggest caches; `DE_MEM_BENCH_SECS=3600` repeats the pass for an hour to show bounded memory.

- **Interaction latency** — `cargo test --release -p de-host-native --features gl-host --lib large_doc_interaction -- --ignored --nocapture --test-threads=1`. Event time and frame time apart (min / median / p95) with the whole chrome open: pan, zoom, hover, select, property edit, undo, redo, drag, page switch; `DE_BENCH_STEPS` sets the repeats.
- **Open, save, export** — `cargo test --release -p de-host-services --test large_document_io -- --ignored --nocapture --test-threads=1`.

An edit costs its own board, not the document. **Scene**: `de_pen_loader::SceneBuildCache::refresh` lays the page out root by root and keeps the scene nodes of every authored root that is deep-equal to the one they were built from; an edit that recorded no undo step (`SetNodeName`, `PatchNodeData`) keeps them too; a changed component (`RefExpander::looked_up` names every one the page used) rebuilds the roots with instances; another page, theme, variable table, font set or document generation, or an id on two roots, rebuilds the whole page. Code that changes the tree without a new revision calls `recheck()`; code that patches `layout_scene` in place reports the ids with `scene_patched`, or the patch outlives the edit; `invalidate()` is for replaced documents and scenes installed from outside. **History**: `SharedDoc::capture_parallel` compares and clones on worker threads, and undo / redo go through `materialize_reusing`, which moves the live document's unchanged subtrees instead of cloning them. The missing-font check after each step reads every text of the document, so it adds the boards up on worker threads (`document_fonts.rs`). **Open** (#517): a source of 512 KB or more is taken apart at its top-level nodes (`payload/source_split.rs`) and `payload/parallel_load.rs` takes them through every step of the one-piece load on worker threads; whatever needs the whole document (a missing id, a motion repair, a missing image, any error) returns `None` and loads in one piece, so a new load step has to be added to both or listed there. **Save** (#517): the folder layout is written by `de_pen_loader::folder_save`, which serializes each top-level node on a worker and notes where the image slots land (`folder_save/slots.rs`), instead of parsing the single-file text back; `asset_folder::externalize_source` stays for documents held as a JSON tree and as what the tests compare with, so a schema change to where images sit goes into both. **Lookups**: a pass over every node must not look nodes up by walking the document (`flow_graph` did, once per node: seconds per edit; it now expands only the boards `interaction_graph/linking_boards.rs` finds a link in), and a few component targets are found with `ref_resolve::first_nodes`, not a document index.

Run them on macOS locally and on Windows by hand (same commands; `process_memory` reads the working set and private commit there). `de_editor_core::memory_report` is the one report type: `CacheUsage { id, bytes, entries, budget, exact }` lines, filled by `WidgetHostNative::memory_report(&backend)` (undo history and chat estimates from core, layout scene, pan cache, slide thumbnails, text layouts, data-URL bytes, browser pages, and `NativeBackend::report_memory`: decoded rasters, thumbnails, SVG paths and rasters, shader textures, compiled shaders). It walks the history once per unique shared node, so build it on demand, never per frame. `de_editor_core::process_memory::current()` (re-exported as `de_host_services::process_memory`) reads RSS / footprint (macOS `proc_pid_rusage` phys footprint, Windows `K32GetProcessMemoryInfo` working set / private commit, Linux `/proc`); both benchmarks print it, so their tables compare.

Budgets. Every cache in this table evicts at a bound; a new cache needs one too, plus a line in the memory report. Still without a byte budget (each reports its bytes): the compiled-shader cache, chat transcripts, the pan bitmap cache (screen-sized surfaces), text layouts, slide thumbnails and the document's encoded image thumbnails (≤ 4 KiB each, owned by the document, #469).

| Cache | Bound | Where |
|---|---|---|
| Decoded image rasters | 384 MB, 4,096 entries, LRU | `NativeBackend` `IMAGE_CACHE_BYTE_BUDGET` |
| Encoded image bytes (data URLs) | 256 MB native / 96 MB wasm, 4,096 entries, LRU | `canvas_viewport_image` `DATA_URL_CACHE_BYTE_BUDGET` |
| Blur-up thumbnails | 4 MB, 4,096 entries, LRU | `skia/image.rs` `THUMB_CACHE_BYTE_BUDGET` |
| Parsed SVG paths | 64 MB of `d`, 65,536 entries | `skia/path.rs` |
| Rasterized SVG paths | 128 MB, 256 entries, least recently used first (a hit refreshes; the newest always stays) | `skia/path.rs` `SVG_RASTER_CACHE_BYTE_BUDGET`, `path_budget.rs` |
| Undo history | 100 steps; cut to 512 MB beyond one copy of the document, never below 20 steps: on the desktop after 30 s idle, in the file-backed `--mcp` server every 10th write (the web host is gone, #401) | `history::HISTORY_CAP`, `history_budget.rs`, `memory_idle.rs` |
| Layout scene | the active page only (rebuilt on a page switch), and after its first edit the page's authored roots, shared with the undo history where equal | `scene_state.rs`, `de-pen-loader` `scene_cache.rs` |
| Live MCP snapshot anchor | dropped 30 s after the last request | `mcp_live/snapshot_anchor.rs` |
| Live MCP document copies (the request's, and after a trial write a second one for the next trial), the page last measured for root placement | both dropped 5 s after the last whole-document call | `mcp_live/document_copy.rs`, `spare_copy.rs` |
| Layout text measurements | 49,152 results, one table for all threads | `de-pen-loader` `measure_cache.rs` |

Where a person sees it (#456): Settings ▸ General's Memory row (`agent_settings_general_memory.rs`: undo history first, then editor caches, then process memory, the locale's decimal separator) reads `de_editor_core::memory_reading`, one process-wide reading the desktop publishes from `new_events` (`de-host-desktop/src/memory_refresh.rs`), never from paint; every change bumps `memory_reading::generation()`, so the row keeps its formatted line until the reading moves and the desktop repaints only then. The footprint and `WidgetHostNative::cache_report` (every line except the history, none of which walks the document) are published every 2 s while the row is on screen in a visible window (its own `WaitUntil`; no wake while the window is hidden or there is no backend), else at most every 15 s on wakes that happen anyway; the undo history's estimate on a worker thread from `history_nodes` (one `Arc` clone per top-level node of each step, no skeleton copy; `memory_report::history_usage_of`), only while the row is on screen and 10 s after the last walk ended; a new document (`document_generation`) drops the old estimate. The timing takes the clock as an argument (`MemoryRefresh::plan` / `next_wake`), so its tests run without sleeping. The debug MCP tool `debug_memory_report` (`de-mcp/src/debug_memory.rs`, `DESIGN_EDITOR_DEBUG_TOOLS=1`) is a `NoNodes` read (`snapshot_pages::NO_NODE_TOOLS`; exempt from the byte-identical narrowed-read test because its reply reads live memory): the footprint, the history walked on the connection thread from its request snapshot, and the published cache lines (with budgets; `null` and a note on a server without a canvas).

Idle trim: `memory_idle::IdleTrim` notes activity on every `mark_dirty` and every pan or zoom tick (`note_viewport_gesture`, `note_viewport_zoom_gesture`), and the desktop notes it on every wake while a chat, a design run or a sub-agent works (`agent_work_running`: a chat, design run, code export, design.md run or sub-agent). The loop wakes once per quiet spell (`memory_idle_deadline_ms`, 30 s after the last use) and runs `run_idle_memory_trim` in `new_events`: the walk runs there (6.7–7.2 ms on #412's document), the dropped steps go to the relief worker, which frees them and then asks the allocator to return free pages (`heap_pressure::release_then_relieve`; macOS `malloc_zone_pressure_relief`, Windows `HeapCompact`, only on this path: a page switch's relief does not compact). The history estimate counts shared top-level nodes once by node count and leaves out the component library, the per-step skeleton (variables, themes) and large strings inside nodes (`history_budget.rs` lists them).

Baseline (v0.6.3, Apple-silicon Mac): a `PenNode` is 2,792 bytes inline, so the document heap is ~550 MB; every live read call materializes the whole document (~100%), and tools that clone the state again reach 200–400% (`snapshot_layout` lays out every page: 6.8 s); the first history step and the first live call's anchor each hold a full copy.

## Shared host logic (the native↔web `widget_host` fork is single-sourced)

The web twin is gone (#401); the shared flows below stay where they are and the native `widget_host` remains a thin arm over them.

`de-host-native/src/widget_host/` and `de-host-web/src/widget_host/` used to be a copy-pasted twin pair, and the copies had silently drifted apart — web's Interactions actions were dead no-ops, native's shift-drag skipped the undo snapshot, native painted two variables menus at once, web's marquee release never synced the entered container, and so on. Every one of those was a *real user-visible bug* found only because the twins were diffed. The fork is now single-sourced.

**Before adding logic to the host, check whether it belongs in one of these.** A host file should be a thin platform arm: hit-test, call the shared flow, run the platform tail. Genuinely platform-specific behaviour stays host-side **with a comment saying why**.

Pure state transitions — no widget types, wasm32-clean — live in **`de-editor-core/src/`**:

| Module                             | Owns                                                                                    |
| ---------------------------------- | ----------------------------------------------------------------------------------------- |
| `host_ui_transitions.rs`           | Chrome-state transitions (the byte-identical twin blocks)                                 |
| `host_press_transitions.rs`        | Press-path chrome transitions                                                             |
| `host_keyboard_transitions.rs`     | Keyboard-driven editor-state transitions                                                  |
| `host_escape_transitions.rs`       | The Escape ladder — exactly one layer dismissed per press                                 |
| `host_drag_state.rs`               | The transient pointer-drag structs both spines used to declare separately                 |
| `host_drag_transitions.rs`         | Canvas press/drag state transitions                                                       |
| `host_variables_transitions.rs`    | VariablesPanel press arms                                                                 |
| `host_variables_commit.rs`         | VariablesPanel draft commits (header renames + per-row Name/Number/String/Color drafts)   |
| `host_settings_commit.rs`          | Settings-modal draft commit                                                               |
| `host_image_panel_transitions.rs`  | Image-node panel transitions (Search / Generate popovers)                                 |
| `host_preset_name_draft.rs`        | The variables preset "save as name" input                                                 |
| `host_wheel_routing.rs`            | Wheel / trackpad routing (pan vs zoom, Shift axis) + line → px per notch (#303)           |
| `request_snapshot.rs`              | `narrowed_snapshot` — see below                                                           |
| `agent_reveals.rs`                 | Before/after node-id diff + staggered reveal bookkeeping for freshly inserted subtrees; one batch's queue is capped at ~6 s (`REVEAL_QUEUE_CAP_MS`, #17) |
| `agent_indicators_wake.rs`         | `reveal_wake`: the generation overlay's wake needs split by purpose (animating, next start, settle, erase frame) + the per-thread burst-smoothing switch |

Widget-typed shared logic lives in **`de-editor-ui/src/widgets/`**:

| Module                                                     | Owns                                                                              |
| ---------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| `press_flow.rs`                                            | Press dispatch — hosts map a hit-test result through it and run only the tail      |
| `chat_click_flow.rs`                                       | Chat-panel click dispatch (`apply_chat_hit`)                                       |
| `property_panel_dispatch.rs` + `_support.rs`               | PropertyPanel action dispatch (was two ~500-line near-verbatim copies)             |
| `property_panel_commit.rs`                                 | Both ends of the PropertyPanel draft lifecycle (`property_focus_initial` + commit) |
| `property_panel_layout_ops.rs`                             | Layout / sizing / typography writers behind the button groups                      |
| `drag_flow.rs`                                             | Canvas node-drag flow                                                              |
| `marquee_flow.rs`                                          | Marquee-release commit (screen→doc rect walk + additive/replace selection)          |
| `image_crop_flow.rs`                                       | Figma-style image-fill crop gesture                                                |
| `image_popover_input_flow.rs`                              | Mouse selection in the image Search / Generate text inputs                         |
| `scroll_flow.rs`                                           | Panel wheel / trackpad-pan scrolling                                               |
| `cursor_hover_flow.rs`                                     | Cursor-move hover resolution                                                       |
| `missing_fonts_flow.rs`                                    | Missing-font prompt: scroll, press dispatch, detection/refresh bookkeeping         |
| `variables_panel_geometry_flow.rs`                         | Floating VariablesPanel placement + resize clamping                                |
| `agent_settings_press_flow.rs` + `_entries.rs` + `_focus.rs` | Agent-settings modal press dispatch, list-entry arms, and input focus seeding    |
| `host_canvas_geometry.rs`                                  | The coordinate invariant (see "Hit-test order")                                    |
| `host_overlay_geometry.rs`                                 | On-screen rects for dropdowns, the three draggable floating panels, StatusBar actions |
| `host_frame_bookkeeping.rs`                                | Per-frame work both spines do around paint (cache owner rotation, layout transitions, animation deadlines) |
| `menu_paint.rs`                                            | Shared dropdown row chrome (hover tint, hit rect, divider) for the file menu        |
| `settings_form.rs`                                         | Shared card-form chrome for the Agent settings sections                            |
| `canvas_generation_visibility.rs`                          | What the last canvas frame showed of the generation overlay; `generation_deadline_ms` keeps 60 fps only for that (#17), both hosts |
| `test_capture_backend.rs`                                  | Test-only `RenderBackend` stub recording `fill_round_rect` calls                   |

`de-editor-ui/src/accessibility_regions.rs` (crate root, not `widgets/`) single-sources the a11y region walk behind native's `widget_host/a11y.rs` and web's `a11y_bridge.rs`.

Outside the widget hosts the same rule applies: settings payload serde lives in `de-editor-host-core/src/settings_payload.rs`, image generate / search in `de-host-services/src/web_image_{generate,search}.rs`, and the `--mcp` / `--mcp-http` argv dispatch in `de_host_services::cli_modes` (the desktop decides what an unknown mode means); every mode runs on its own 64 MiB-stack thread (`cli_modes::on_mode_stack`), because a debug daemon outgrows Windows' 1 MiB main thread (#227). Desktop no longer carries drifted copies of any of them.

### `EditorUiState` split + narrowed snapshots

`de-editor-core/src/editor_ui_state.rs` is a spine over seven siblings (`chrome`, `defaults`, `git_panel`, `groups`, `methods`, `pickers`, `tests`), with re-exports keeping every import path stable. Three measured field clusters became substructs in `editor_ui_state/groups.rs` — `PreviewState`, `SizeToggleState`, `DesignMdPanelState` (192 → 176 flat fields). Larger clusters were rejected on workspace touch-count, so don't group further without measuring.

`request_snapshot::narrowed_snapshot(&mut EditorState)` is the sanctioned way to hand editor state to a worker thread. The MCP request path, the chat-launch path, and the desktop design pump's per-apply-ack all use it: it drops `chat` / `codegen` / `theme_presets`, which grow with session length and are read by no consumer on the worker side. A full `EditorState::clone()` on a request path is a bug.

Live MCP reads share instead of copy (#456). (1) **The request state is shared with the tools**: `process_message_with_write_applier` wraps it in `de_editor_core::shared_state::SharedState` (an `Arc` that copies on the first write, `DerefMut` → `Arc::make_mut`; taken through the `TakenState` guard, which puts it back on drop, so a panicking tool never leaves the caller's state hollow), and the tools that used to clone it (`snapshot_layout`, `find_empty_space`, `read_nodes`, `batch_get`, `find_nodes`, `execute`, `batch_design`, through their `*_shared` constructors; `ProgramCtx::from_shared` simulates on it) hold that handle, so a read copies nothing beyond the request's own state and a write copies at most once. The `*_snapshot(&EditorState)` constructors stay for the in-app agent and tests. (2) **A read names its pages**: `de_mcp::snapshot_pages::for_call` is an allowlist (`NoNodes`: history depth, viewport, variables, themes; `Page(pageId | active)`: `snapshot_layout`, `read_nodes`, `batch_get`, `find_empty_space`, `get_screenshot`, and `execute` when the script names no write call); everything else is `All`. The pump (`mcp_live/snapshot_anchor.rs`, an idle timeout around core's `request_snapshot_pages::PageAnchor`, which the benchmark drives too) captures only those pages plus every page an instance may resolve against (`request_snapshot_pages::PageNeeds`: pages holding a master or the target of any `ref`, a `ref` in `descendants` or a string in `props`; recomputed once per document revision, and only for a one-page read: a `NoNodes` read never walks the document) through `request_snapshot::shared_snapshot_pages`; the other pages keep their metadata and carry no nodes, and the anchor keeps the pages it already had (`SharedDoc::merged_pages`). The connection answers from that partial state with an applier that refuses writes (`connection::serve_narrowed_read` → `mcp_serve::process_narrowed_read`); a call that writes anyway is run again on the whole document, so no write is ever computed against a partial one, and an `execute` script that writes renders and exports nothing in the refused run (`ScriptRenderer::only_for_read_only_scripts`), so its screenshots and files come once, from the full run. `mcp_live_pages_tests.rs` requires every narrowed call shape to answer byte-identically to the whole document (also through an anchored capture), every allowlisted tool to have a call shape there, and the page needs to follow an edit made through the pump. (3) `snapshot_layout` / `find_empty_space` lay out only the page they read (`de_pen_loader::editor_state_to_page_layout_scene`). A new read tool that only looks at one page belongs in the allowlist, with a call shape in that test.

Live MCP writes cost what they change, not what the document holds. (1) **One kept copy** (`mcp_live/document_copy.rs`): the connection's owned document stays 5 s after a call, and the next call replaces only the top-level nodes whose `Arc` changed (`SharedRequestSnapshot::refresh`), so it is always the whole current document; a tool gets it as a `SharedState`, so its own writes never reach the kept copy. Tools that check a write against the document take `impl Into<SharedState>`; one that clones `state.doc` in its constructor puts the full copy back on every call. (2) **The connection does not repeat a write** the UI applied (`mcp_serve::process_message_with_remote_applier` replays it only if the same message holds another write). (3) **Write runs** (`de_editor_core::write_run`): a batch, and a simulation nobody undoes (`begin_write_run`), searches the highest `n{N}` counter once, records no per-line undo step and remembers where the last authored insert found its parent (checked again on use, dropped by anything but an append); ids above the counter are free without a lookup. A command that can change ids any other way than an authored insert drops the counter, so a new command is slow until `keeps_known_ids` lists it, never wrong. (4) **Overlap warnings and root placement lay out what the write reached**: `root_diff::affected_roots` names the changed roots plus every root reading them through instances or repeated ids, and `None` (variables, themes, document state changed) falls back to every page. (5) The undo step and the repair baseline share nodes with the last snapshot (`with_history_sharing`, `WriteBaseline::capture_shared`). (6) **Trials reuse one document** (`de_editor_core::spare_copy`): `batch_design`, `execute`, the overlap check and root placement write on a copy of the request's `SharedState`; its document goes back to the `SpareCopy` and the next trial makes it equal again by comparing every top-level node, whatever the last one did to it. Clone the `SharedState`, not the `EditorState` behind it, or the trial is a full copy again. (7) **Layout on the connection thread**: text measurements are shared by all threads (each connection has a new one), and a page of 1,500 nodes or more without a repeated id lays its roots out on worker threads (`workers::on_workers`); `snapshot_layout` with a `parentId` lays out that board alone unless another root repeats one of its ids (`read_tools_scope`). (8) **Root placement keeps the boards it measured** (#517): `de_pen_loader::RootBounds` lays out only the page roots that are not deep-equal to the ones it measured before, by the rules of `SceneBuildCache` (both build through `root_builds`). It is left aside with the `SpareCopy` (`SharedState::with_aside`) and goes with it; whoever takes something from there compares it with the document at hand first. Each of these has a test that compares it with the full walk it replaced.

## Home (#22, #402)

`home_surface*.rs`: a sidebar (Recents, Templates, Design systems, Settings, and the MCP status line at its foot, which opens the connect popover), a top bar (language, Open file, New file), the 720 px prompt column (heading, kind chips, composer, import links) and Recent over the whole main area. `home_layout` is the one rect set for paint and hit-test; rows that may wrap go through its `flow_row`. The hit tables sit beside the paint (`sidebar::NAV`, `imports::LINKS`). Below 900 px the sidebar is an icon rail.

## Command palette and find layers (#395)

One modal, two modes. State and every transition live in `de-editor-core/src/command_palette.rs` (+ `command_palette/{commands,fuzzy,keys,rows}.rs`): `PaletteCommand` is the command table (label key, per-platform chord as `&'static str`, English keywords), `fuzzy_score` ranks (exact > prefix > word start > substring > subsequence, shorter label wins a tie), rows carry pre-resolved labels so paint never allocates. Commands mode ranks commands, pages, components (insert a linked instance), variables (open the panel) and recent files, listed under `PaletteGroup` captions (#402): the group holding the best match leads, so Enter always runs the best one; `CommandPaletteState::row_top` is the one walk paint, hit-test and the keyboard's reveal use, captions included. Combine as variants is listed only when it can run. The last row (also Cmd/Ctrl+Enter from anywhere) puts what was typed into the agent's composer, unsent; a chat with a draft or a running turn is left alone and the request gets a new one (`put_request_to_agent`). A new `PaletteCommand` needs a group, a glyph (`command_palette_icons.rs`) and its host arm. Find layers (`de-editor-core/src/find_layers.rs`, shared with MCP `find_nodes`) searches **every page**: free text (name, then text content, then id) plus `type:` `id:` `name:` `text:` `fill:` `var:` `component:` filters; Enter switches to the match's page, selects and frames it (`command_palette_flow::frame_nodes`), Shift+Enter selects every match on that page, Tab moves to the replace field whose Enter / Replace all rewrites the matched text on every page as one undo step (styled runs per run, locked layers skipped). Widget: `de-editor-ui/src/widgets/command_palette_{panel,flow}.rs`; native arm `widget_host/command_palette_dispatch.rs` maps each command onto its shortcut call and queues runner-only ones (file dialogs, Git panel, new chat, recent files) on `editor_ui.palette_runner_request`, which `DesktopApp::drain_palette_request` runs through `apply_menu_action`. The palette is modal like Rename layers: `modal_dialog_open()` guards the document chords. Shift+Enter and Replace run on every match (`find_all_layer_matches`, uncapped), the rows on show stop at `MAX_FIND_RESULTS` (500). Text matches compare the raw content (lowercased), the same text a replace rewrites; rows show it whitespace-collapsed. Opening the palette ends an inline canvas text edit (`text_edit_commit`). Known cost: each query edit re-walks the document and lowercases names / ids / text (no index); fine for documents of tens of thousands of layers, an index keyed on the document revision would be the next step.

## Vector path operations (#388)

- **Crate `de-path-ops`** (skia, raster-only): scene node → outline
  (`outline.rs`: rect / frame corner radii per corner, ellipse arcs and
  donuts as conics, polygons and stars, path `d` fitted like the painter
  or its anchors' cubics, a line / open path contributes its stroke's
  outline, a group the union of its children; rotation and flips about the
  painter's pivot), booleans over `Path::op`, `stroke.rs` (outline stroke
  with cap / join / dash / inside-centre-outside alignment, offset path
  with round / miter / bevel joins), `convert.rs` (skia verbs → editable
  `Subpath`s **without sampling**: quads raised exactly, conics to cubic
  arcs, split past a quarter turn; 1/1000 px rounding), `plan.rs` (result
  + sources + frame origin) and `apply.rs` (`apply_path_operation`, the
  one entry the desktop keyboard, Edit ▸ Path menu, layer context menu,
  align toolbar and property panel share). Two circles union to ≤ 8 cubics.
- **Boolean groups**: `PenNode::Boolean` (jian `BooleanNode` = a flattened
  `GroupNode` + `op`, kemalcalak/jian#28); `PenNode::group_body()` covers
  group logic for both. The loader turns its payload (kind `boolean:<op>`)
  into a scene `Path` whose `svg_path` is the boolean of the children
  (`de-pen-loader/src/layout_scene/boolean.rs`), painted with the group's
  own fill / stroke; the children stay in the scene **hidden** (no paint,
  hit-test or export) for selection. So paint, hit-test, SVG / PPTX /
  structured-HTML export all see the computed path; the authored-tree
  codegen (HTML / framework export, MCP `codegen_export` / `export_html`)
  runs on `de_pen_loader::bake_boolean_groups`. Subtract removes the
  others from the bottom-most child. Without `skia-measure` a boolean
  group paints as a plain group.
- **Core** (`de-editor-core/src/path_ops/`): `EditorCommand::Path(PathCommand)`
  = `Commit` (sources replaced by one path at the first source's slot,
  doc-space subpaths mapped into its frame; kinds Boolean / Flatten /
  OutlineStroke — paints with the stroke's paint and keeps a filled source
  under it — / Offset), `CreateBooleanGroup` (same-parent nodes, paint
  order), `SetBooleanOp`, `Simplify` (`vector_edit::simplify_subpaths`:
  straight-run corners, duplicates, smooth points one cubic replaces),
  `Reverse`. Canvas entry points mint ids from the host counter
  (`commit_canvas_path`, `create_canvas_boolean_group`).
- **UI**: Cmd+Alt+U/S/I/X make a boolean group (or switch a selected
  group's op), Cmd+E Flatten, Cmd+Shift+O Outline stroke; Edit ▸ Path
  (macOS menu) adds Offset outward / inward (1 px, round), Simplify and
  Reverse; the Position header shows a boolean group's four ops + Flatten,
  or a shape's Flatten / Outline stroke / Simplify / Reverse
  (`property_panel_path_ops.rs`); the layer menu adds Flatten and Outline
  stroke; the layer row shows a boolean group's op icon.

## Stroke ends and miter limit (#389)

- **Schema** (kemalcalak/jian#30): `PenStroke.strokeStart` / `strokeEnd`
  (`StrokeEndCap`: none · round · square · line_arrow · triangle_arrow ·
  reversed_triangle · circle · diamond; an unset end uses `cap`, an absent
  cap on an open stroke is round) and `miterLimit` (absent = 4). They ride
  through `StrokePayload` onto jian's render `StrokeStyle` (`start` / `end`
  / `miter_limit`, `fills::StrokeShape::apply`); backends apply only the
  miter limit (`backend/skia/stroke_style.rs`). `StrokeStyle` stays small
  and `Copy` (a size test guards it): a `widthProfile` (boxed on the
  schema stroke) is baked into geometry by the scene builder, never carried
  on the render style; `StrokeWidthProfile::stops()` is the one place its
  limits apply (width clamp 16, 32-stop resample). A path's vertex radius
  is `vertexRadius`, not `cornerRadius`: older files carry a path
  `cornerRadius` whose outline is already rounded, and it stays ignored.
- **Lines keep their direction.** The scene keeps a line's box normalised
  and `SceneNode::line_direction` (`SceneLineDirection`, from the signs of
  `x2` / `y2`) beside it; `SceneNode::line_endpoints()` is the start and
  end every consumer draws (canvas, SVG / HTML `<line>`, PPTX `flipH` /
  `flipV`, path-ops outline, hit-test), so an up-right line is not its
  box's top-left → bottom-right diagonal and `strokeStart` stays on the
  start.
- **Geometry** is built once per scene, never per frame:
  `de_editor_core::stroke_geometry::stroke_end_geometry` turns a line's
  segment or an open path's subpaths into SVG strings in node-local doc px
  — the centre line trimmed under filled heads, the filled end shapes, the
  line-arrow arms (`head_length(w) = 4 + 3w`, tip on the end point) — plus
  a disc per marker for hit-testing (`SceneStrokeGeometry::head_hits`), and
  the scene builder stores them on `SceneNode::stroke_geometry`
  (`de-pen-loader/src/layout_scene/stroke_geometry.rs`; a `d` path is
  fitted to its box like `fit_path_to_rect`). `CentreLine::Solid` strokes
  the centre line with butt caps and draws every open end as a fill shape
  (the inner ends of a multi-subpath stroke get the authored cap);
  `CentreLine::Dashed` keeps the authored cap on every dash (dots are
  zero-length dashes only a round cap draws, so a dotted line never goes
  invisible) and shortens the head ends by half a width so no dash cap
  pokes past them. Every filled shape winds the same way and fills
  nonzero, so overlapping heads never cancel. `StrokeEnds::from_parts` is
  `None` when no end is set or both equal the authored cap (the backends
  draw it). Closed shapes have no ends. A live bounds patch never touches
  a node with stroke ends or a reversed line (`canvas_scene_patch`): their
  scene data is built from the box, so they rebuild.
- **Paint / exports**: the canvas draws the geometry instead of the plain
  stroke (`canvas_viewport_stroke_paint::paint_stroke_geometry`: centre line
  in `centre_line_style`, `fill_svg_path_with_fill_rule` heads (nonzero),
  mitred undashed arms; rich stroke paints mask it like any stroke), so PNG
  / PDF match. SVG and the structured HTML export write the same three
  paths (`svg_export::write_stroke_geometry`), as paths rather than
  `<marker>`s because Figma's SVG import drops markers; SVG writes
  `stroke-miterlimit` and SVG import reads it; the HTML export's inline
  polygons and paths write `stroke-linejoin` / `stroke-miterlimit`. PPTX
  writes the line's `cap`, join / `<a:miter lim>` and `<a:headEnd>` /
  `<a:tailEnd>` (`export_pptx/line_style.rs`, `xml::line_element_open`;
  closed shapes go through `line_element`, which drops the ends); a
  reversed triangle or different caps on the two ends rasters the line
  (`unexpressible`). Hit-testing (jian `layout_scene_hit.rs`) adds the head
  discs to the line / path segment test.
- **Panel**: Start / End rows (dropdowns on the shared Interactions popover,
  `InteractionMenuTarget::StrokeEnd`, plus a swap button) on lines and open
  paths, and a Miter field while the join is miter
  (`property_panel_stroke_ends.rs`, `PropertyFocus::StrokeMiterLimit`). The
  snapshot's open-path check keeps the answer for the last `d` it parsed.
  The labels' fit is checked on the native backend's real metrics in all
  15 locales (`cut_end_labels`, `widget_host/stroke_ends_width_tests.rs`).
  MCP: `set_node_stroke_style` takes `stroke_start`, `stroke_end`
  (`"auto"` / null unsets an end, so it falls back to `cap`),
  `miter_limit`.

## Variable-width strokes (#389)

- **Schema** (jian `PenStroke.widthProfile`, `Option<Box<StrokeWidthProfile>>`):
  a preset (`uniform` · `taper_start` · `taper_end` · `taper_both`) or
  `custom` points (`t` along the path `0..=1`, `width` a multiple of the
  stroke thickness, clamped to 16×). `StrokeWidthProfile::stops()` is the
  one place the limits apply (32-stop resample); an empty stop list is a
  uniform stroke. A profile applies to lines and paths (open or closed),
  per subpath from its first point to its last; `align` and dashes do not
  apply to it.
- **Geometry** (`de_editor_core::stroke_geometry::variable_width`, in
  `de-editor-core` beside the arrowhead geometry so the loader, canvas
  and exports share one build; no backend or jian change):
  `variable_width_geometry` flattens the centre line, inserts vertices at
  the stops and 48 even splits, offsets by half the local width along
  mitre normals, and writes one strip polygon per smooth stretch, a disc
  at each turn over 35° (round join) and at round caps (square caps are a
  strip; head ends draw their own shape through `stroke_end_geometry`,
  whose trimmed centre line the profile runs along). Closed paths without
  sharp turns are an annulus (two opposite rings). Every shape winds
  clockwise on screen, so the nonzero fill never cancels. The result is a
  fill only (`SceneStrokeGeometry { stroke_d: "", fill_d: outline,
  arms_d }`; `head_hits` carry discs over the parts wider than the base
  stroke for hit-testing, and `scene_bounds::stroke_geometry_reach`
  widens layer / export bounds by them), built once per scene by
  `de-pen-loader/src/layout_scene/stroke_geometry.rs`. The canvas,
  PNG / PDF (same painter), SVG (`<path fill>` outline) and the HTML
  export (inline SVG) therefore need no new code. A live bounds patch of
  a line with a profile rebuilds the scene.
- **Editing**: `StrokeStyleWrite.width_profile` / `StrokeStyleEdit::
  WidthProfile` (`fills/stroke_style.rs`; `fills/width_profile.rs` holds
  the dropdown's `WidthProfileChoice` and `canonical_width_profile`, which
  stores a preset without points, a custom profile as its canonical stops
  and an all-one profile as none). The Stroke section's Width row
  (`property_panel_stroke_ends.rs`, `InteractionMenuTarget::StrokeProfile`
  on the shared popover) shows on lines and paths; a pick is one
  `set_selected_stroke_style` step. MCP `set_node_stroke_style
  width_profile` takes a preset name or points (`[{"t","width"}]`,
  `[[t, w]]` or `{"points": …}`, listed in `structured_arg_allowed`).
  Width handles along the path in vector edit mode are not built yet.
- **Pencil pressure**: the desktop host latches the force of a winit
  `Touch` (a pen or touch with force; none of it on macOS, where winit
  forwards no tablet force and a mouse or trackpad stays uniform) with
  `EditorState::set_pointer_pressure`; the Pencil records it per sample
  (`ui.pencil_pressure`) and `pencil_pressure::profile_from_pressure`
  turns it into a custom profile on release (smoothed, ≤ 12 stops,
  factor `0.25 + 3·pressure`); readings that never vary write none.
- **PPTX**: DrawingML has one line width, so a line is written at the
  outline's average width (`export_pptx/line_style.rs`
  `variable_width_average`, `average_outline_width`) and the deck's
  `DeckPptxExport::warnings` (also `export_deck`'s `warnings`) says so; a
  path is rastered through the painter, which draws the outline.

## Corner smoothing, rounded vertices and drawing constraints (#389)

- **Schema** (kemalcalak/jian#30): `cornerSmoothing` (`0..=1`, Figma's
  corner smoothing; absent = 0) on frames, groups and rectangles
  (`ContainerProps`), polygons / stars and paths; a polygon's
  `cornerRadius` (one number) rounds every vertex, a path's `vertexRadius`
  rounds its sharp vertices between straight segments.
- **Geometry** (`de_editor_core::corner_geometry`, pure, tested): Figma's
  squircle (the `figma-squircle` construction: the corner starts
  `p = (1 + s)·t` from the vertex, a circular arc covers the middle
  `(1 − s)` of the turn, cubics ease in from the edges), generalised to any
  vertex angle; neighbouring corners share an edge largest first and a
  corner over its share loses smoothing before radius
  (`corner_geometry/budget.rs`). `rect_outline`, `polygon_outline`,
  `round_corners`, `outline_path_data`.
- **Scene**: the builder (`de-pen-loader/src/layout_scene/corner_path.rs`)
  stores the outline once per scene on `SceneNode::corner_path`
  (`SceneCornerPath`: `d`, bounds, the inside / outside stroke centre line,
  a flattened `hit_ring`) for a smoothed rect / frame / group, a rounded
  polygon or star and a path with a vertex radius; a path's stroke ends
  follow the rounded line. A rect with smoothing 0 or radius 0 gets none,
  so the rounded-rect fast paths are unchanged. The outline's bounds come
  from its subpaths, never from parsing `d` back. A live bounds patch of a
  smoothed box or rounded polygon rebuilds that node's outline alone from
  the scene node's corner fields (`de_pen_loader::rebuild_box_corner_path`);
  stroke ends and reversed lines still rebuild the scene
  (`canvas_scene_patch::box_shaped_scene_data`), and paths never patch.
- **Paint / hit-test**: fills draw inside a clip to the outline, strokes
  follow it (or its own centre line for inside / outside), `clipContent`,
  backdrop effects and image fills clip to it
  (`canvas_viewport_corner_path.rs`); jian's hit-test reads `hit_ring`.
- **Exports**: SVG writes the outline as a `<path>` and clips to it
  (per-corner radii are exact there, so they no longer warn); the
  structured HTML export clips a smoothed box's background layer and its
  children with `clip-path: path()` and draws polygons and paths as their
  outline; PPTX writes a `custGeom` (`export_pptx/cust_geom.rs`) for
  smoothed boxes and every polygon and star; path ops (boolean, flatten,
  outline stroke) read the same outline; the HTML / Tailwind codegen draws
  rounded polygons and paths as their outline (`flex/shapes.rs`; CSS
  `border-radius` cannot smooth, so a smoothed box there keeps plain
  rounded corners). PNG / PDF use the canvas painter. Figma import keeps
  `cornerSmoothing` natively, imports a rounded star as a star polygon with
  its `cornerRadius` / `cornerSmoothing` (`star_converter.rs`) and rounds
  vector networks with the same geometry.
- **de-figma depends on de-editor-core** (a normal dependency since #389,
  before only a dev one), decided rather than moving the geometry out:
  the import must round and range stars exactly like the editor, and the
  shared code (`corner_geometry`, `vector_edit::Subpath`, `star_shape`)
  already lives there with its tests. Both crates are wasm32-clean and
  de-editor-core never depends on de-figma, so no cycle or platform code
  comes with it. A separate geometry crate is worth it only if another
  leaf crate that must not pull the editor core needs the same geometry.
- **Editing**: `EditorCommand::SetNodeCorners { radii, smoothing }`
  (`command_node_attrs/corners.rs`) writes per-corner radii and smoothing
  in one step and refuses, untouched, what a kind cannot store
  (`corner_support`). The Position section's Smoothing row (slider +
  percentage, under the radius row once a corner is rounded) is one undo
  step per drag; paths get the radius field. MCP `set_node_corner_radius`
  (`de-mcp/src/node_attr_corners.rs`) takes `radius` as one number or
  `[tl, tr, br, bl]` (an array argument, listed in `structured_arg_allowed`)
  and `smoothing` as a fraction `0..=1` or a percentage string `"60%"`;
  a bare `60` is refused.
- **Drawing** (`de_editor_core::draw_constraints`): Shift keeps a drawn
  rect / ellipse / frame / polygon / star square and a line on 45° steps,
  Alt / Option draws from the press point, both combine and apply mid-drag
  (`set_modifier_shift` / `set_modifier_alt` redraw an in-flight create
  drag and return whether to repaint). The host arm is
  `widget_host/create_drag.rs`. A drawn line writes its start and its end
  relative to it (`EditorState::set_selected_line`, `x2` / `y2` as the
  loader reads them), so it keeps its direction.

## Canonical `.de` loader (v0.8.0+)

The document extension is `.de`; `.op` and the old `.pen` alias no longer open. pen.dev `.pen` files are an import only: they open as an untitled document and are never written back.

`design-editor/src/pen_doc_adapter.rs` bridges the canonical `jian_ops_schema::PenDocument` into the desktop's private `DocPayload` so files saved by the TS editor, Jian apps, or any other tool emitting the canonical schema load through the shared parser. Adapter responsibilities:

1. **Variant routing** — all 12 `PenNode` variants (frame / group / rectangle / ellipse / line / polygon / path / text / text_input / image / icon_font / ref) become `NodePayload`. Image / TextInput / IconFont degrade where their renderer isn't wired yet (image → grey placeholder rect; text_input → text node with seeded value / placeholder; icon_font → `NodeKind::Other("icon_font")` with `iconFontName` stashed in `text`).
2. **Layout via `jian_core::layout::LayoutEngine`** — taffy-backed flex solver, with the canonical `clipContent` / `justifyContent` / `alignItems` semantics. Each page-root gets its own engine pass; harvested rects are offset by `(base.x, base.y)` so multi-design files (e.g. `pencil-demo.op`'s 14 side-by-side mock-ups) spread across the infinite canvas instead of overlapping at origin.
3. **Text measurement via `jian_skia::SkiaMeasure`** — real skia paragraph shaper plugged in with `LayoutEngine::with_backend(Rc::new(SkiaMeasure::new()))`. Replaces the default `EstimateBackend` (~10% character-count heuristic) so `fit_content` text frames size against the same glyph advances `draw_text` paints with.
4. **Version tolerance** — `persistence::load_canonical` retries with `version` rewritten to `"1.0"` when the canonical schema rejects on a legacy major (e.g. pencil-demo.op's `version: "2.8"`), so older TS files still load best-effort.

**Image thumbnails are per document (#469).** `EditorState::image_thumbs` (jian `image_thumbs::ImageThumbs`) owns the document's blur-up thumbnails: `from_document` takes the table parsed with the document (`ImageThumbs::take_for_document`, empty when there is none), every save writes from it (`doc_io::save_to_path` / `save_single_file_to_path` / `CanonicalSaveSnapshot` / `write_canonical_document` / MCP `save_document`), and runtime stores go into it (scene-template adopt, the Figma import, the desktop decode worker, which gets the painted document's table with each `ImageDecodeHost::pump`). Clones share the table (a request snapshot is the same document). `replace_document` takes a replacement's own table when it was parsed with one and keeps the current one otherwise; `replace_document_with_undo` gives the replacement a fresh table holding both (`ImageThumbs::merged_with`), so an undo brings the old document back with its thumbnails; the desktop open (`install_open_document`) always gives the new file exactly its own. Paint finds a thumbnail whenever an image has no decoded raster: no bytes yet (an unfetched URL, a missing asset), still decoding, or failed. Painters look it up by paint id through `thumb_for`, which reads the calling thread's table: the native host paints inside `image_thumbs::with_thread_table` over its document's table, and every `ScenePage` built from an editor state carries that state's table (`ScenePage::image_thumbs`, `SceneImageThumbs::scope`), which the headless renderers paint inside (de-render-export page / node rasters and PDFs, MCP screenshots and exports, `capture_preview`, clipboard PNG, Home previews, HTML / PPTX raster fallbacks). So an MCP call with `filePath`, `de agent --parallel` tasks, concurrent headless renders and a background import never touch another document's thumbnails, and no capture / restore guard is needed. Outside a scope `thumb_for` falls back to one process-wide table that only single-document runtimes set (`set_active`, jian's runtime loader through `activate_for_document`, which installs a fresh table and never writes into the previous one); nothing in this workspace calls `set_active`. The native backend's decoded-thumbnail cache is keyed by paint id and checked against the encoded bytes (`ThumbCacheEntry::fingerprint`), because two documents may give one image source different thumbnails. The memory report lists the document's table as `image_thumbnails_encoded` (at most 4 KiB per entry, dropped with its document).

**Nesting limit (#464).** A document nests at most `de_util::nesting_depth::MAX_NODE_DEPTH` (128) nodes deep. Typed parsing, `Clone` and layout recurse per level (release about 16 KiB, debug about 106 KiB), so a deeper one would overflow the stack and take the process with it. `load_canonical*` scans the source without recursing (`json_depth`), sizes its stack from the result and refuses a deeper document with `DocumentLoadError::TooDeep`. Writes keep to the same limit: a command that would pass it is refused before it places its nodes, and a mutator that nests nodes asks `EditorState::fits_under` (or its siblings) first and hands a refusal to `refuse_nesting` / `admits`, so MCP names it (`nesting_refusal`, carried back from the UI thread in the write's answer) and a canvas edit run through `say_nesting_refusal` shows a toast. The reason is only ever recorded where the write is refused; nothing runs a command again to find it. The core tests measure the document around every command, so a new `EditorCommand` that forgets to ask fails there.

A drag ends through `finish_gesture` (`gesture_step.rs`): refused, it puts back the undo step it began with, redo included. Agents, image fetches and library syncs write during a drag, many without an undo step, so the gesture reports its own writes to its `HistoryStep` (`notice_writes` before, `wrote` after) and any other revision counts as somebody else's; then only the gesture's own moves, lifts and copies are undone and the other write stays. The way back is kept per node: a value the gesture did not leave is the other writer's and becomes the one to go back to, and a node both of them placed is left where it is (`nesting.notAllBack`). New code that writes the document as part of a node drag has to report it. A worker thread that clones, lays out or parses a whole document gets `DOCUMENT_STACK_BYTES`, not the 2 MiB default.

Instances count twice (#511). A chain of components that each show the next is flat as authored and endless once expanded, so `ref_resolve` stops every expansion at level 128 (`ref_resolve/cut.rs`; deeper content is not drawn or exported) and a walk that follows instances by itself has to stop there too. An edit that brings an instance is refused when it would not be drawn whole, wherever its place is shown (`nesting_depth/shown.rs`; what an instance owns in `descendants`, slot content included, counts from where its key leads in the master), and so is a component-set write that would leave any instance cut (`cuts_more`); plain nodes added inside a component are not, and an instance that is already cut may be moved, duplicated or cut and pasted. An instance placed inside a component costs one walk of the document; a write run and a drop of many nodes keep that result and count what they place and move (`nesting_depth/uses.rs`, `keeps_instance_uses`). `cut_instances` lists the instances an older file already cuts: opening it warns and `lint_document` reports `instances-too-deep`. A Git merge or pull reads the documents it would change from the merged tree and stops with `GitError::TooDeep` before anything is checked out, unless our side already has the document as deep (`de-git/src/merge_check.rs`).

**The two version fields (#408).** `version` is the Design Editor release that last wrote the file; `formatVersion` is the schema version (`jian_ops_schema::version`) and the one readers check. A new document is born with the release (`EditorState::new` / `starter`), and a document opened or imported through doc_io (`.de` / `.pen` / `.pptx`) or the desktop Figma and HTML imports is built with `EditorState::from_opened_document`, which re-stamps it (`de_editor_core::document_version::stamp_product_version`), so the next save through any writer (Cmd+S, the background snapshot save, MCP `save_document`, the file-backed MCP servers) records the release that saved it; opening does not mark the document edited. The schema keys a parsed document's pending `imageThumbs` seed on its `version` buffer, so `from_opened_document` takes the thumbnails before it stamps; stamping first lost them for every file this release did not write, legacy schema and older releases alike (#458). Exception: Save As of an unedited document copies the file's bytes and rewrites only `editorMeta` (`copy_clean_document_with_editor_meta_to_path`), so the copy keeps the old `version` until it is edited and saved. Files without `formatVersion` are the legacy schema, where older tools used `version` itself as the schema marker and the loader still falls back to it; a 1.x marker moves to `formatVersion` (`major.minor`, capped at the current schema) when stamped, so readers see the same schema version. This editor writes no `formatVersion`, so the rule relies on the product being 0.x; `document_version::tests::product_is_still_0x` fails at 1.0 so it gets revisited. Not stamped yet: the live MCP whole-document sync (`POST /api/mcp/document`).

`pen_doc_path_bounds.rs` ports `pen-core/src/path-anchors.ts::getPathBoundsFromAnchors` — cubic Bezier derivative roots + extrema sweep — so authored paths with handles/curves scale into their `width` / `height` box the same way the canonical renderer paints.

### Linked component libraries (#15)

A document links other `.de` / pen.dev `.pen` files as live component libraries. Links persist in `editorMeta.libraries` (`{path, alias?, masters[], variables[]}`; paths relative to the document folder, absolute only before the first save). Types: `de-editor-core/src/library_link.rs`; sync (pure): `library_sync.rs`; files: `de-pen-loader/src/library_files.rs`.

- Library masters are cached on the hidden `Components` page with ids verbatim, so `ref` instances resolve through the normal cross-page resolver and keep rendering when a library goes missing. `masters` records ownership: a re-sync replaces exactly those nodes; a master whose ids a local node already uses is skipped (status `conflicts`). Owned variables follow the library, local names win; theme axes are add-only.
- `doc_io::load_editor_state_with_report` re-reads every link on open (pen.dev `imports` become links, `alias:` prefixes are dropped); `set_file_name_display` rebases links on Save As. Desktop `library_io.rs` polls link stamps once a second on a thread and re-syncs on `DesktopEvent::LibraryChanged`.
- Sync is not an undo step; `undo` / `redo` call `reconcile_library_masters` so history cannot roll a library back. Unlink keeps masters an instance still uses as local components.
- Surfaces: the Components tab's Libraries section (`component_browser_libraries.rs`; Link / Reload queue `LibraryRequest`), MCP `list_libraries` / `add_library` / `remove_library` (`de-mcp/src/library_tools.rs`, `EditorCommand::Library`).

### PowerPoint import (#246)

`de-pptx` (pure Rust, wasm32-clean: `zip` + `roxmltree`) turns a `.pptx` into a `PenDocument`: one `layout: none` frame per slide at `sldSz`, in `sldIdLst` order, on a 4-column grid (80 px gaps), speaker notes as `note` annotations under their boards. Placeholders inherit box and text style slide → layout (by `idx`, then type) → master (by family) → `txStyles` → shape `fontRef` → `defaultTextStyle`; colours resolve through the colour map and theme with the DrawingML modifiers. Pictures ride as `op-image:` refs resolved inside `image_src::intern::with_load_scope`, so a logo repeated on every slide is one allocation. Charts / SmartArt / OLE / media take their stored fallback picture or a labelled placeholder and are counted in `PptxImport::warnings`. Entry points: `doc_io::load_editor_state_with_report` (desktop Open / drop / Import ▸ PowerPoint; unbound like pen.dev, `refuse_overwrite` blocks saving onto a `.pptx`), MCP `import_pptx`, CLI `de import:pptx`. Imported decks are tagged `EditorState::tag_as_deck`. Motion (`de-pptx/src/motion.rs`) is the export's mapping (#245) read backwards: `<p:transition>` → `slideTransition` (`p14:dur` when present, else the named speed), each main-sequence entrance → a two-stop `mount` animation (fade filter → opacity, `ppt_x` / `ppt_y` formula start → translate in slide px, `ppt_w` / `ppt_h` → scale, accel / decel → easing, `repeatCount` → iterations), with-previous / after-previous / on-click steps flattened into delays from the slide's start; exits, emphasis and motion paths stay static with a warning. The name tables (`EntrancePreset`, `TRANSITION_ELEMENTS`, `TRANSITION_SPEEDS`) live in `de_pptx::motion_table`, which `export_pptx/motion.rs` uses too.

## Font weight + text wrapping

- **Numeric-string `fontWeight`** — `.de` files emit weights as JSON strings (`"700"`, `"600"`, `"normal"`). Both `vendor/jian/.../layout/mod.rs::resolve_weight` and `pen_doc_adapter::resolve_font_weight` parse numeric strings first, then fall back to lucide-style named weights (`bold`/`semibold`/`medium`/`light`/`thin`/`normal`/`regular`/`extralight`/`extrabold`/`black`/`heavy`/`demibold`/`ultralight`/`ultrabold`/`hairline`).
- **`Node.text_wrap: bool`** — set only when the schema authored `textGrowth: fixed-width` (or `fixed-width-and-height`). Canvas paint wraps text only when this flag is true; otherwise paints single-line at the authored width so font-fallback overshoot doesn't break lines the TS app shows on one line. `\n` characters split into multiple lines either way.
- **`wrap_text` (canvas_text_wrap.rs)** — greedy CJK-aware line breaker mirroring `pen-renderer/paint-utils.ts::wrapLine`. Per-character breaks for CJK codepoints (CJK Unified + Extension A, Hiragana/Katakana, Hangul, CJK symbols, full-width), word breaks for Latin runs, blank-line preservation on empty `\n` segments. Takes a `TextFace` (family, weight, italic) and measures through `measure_text_family_styled`, so lines break where the painted face does (#178); the caret, alignment and auto-width shrink in `canvas_text_edit` use the same face. Lines break at the node's exact width (`canvas_text_wrap::wrap_width`, #186; the retired TS `min(5%, fontSize / 2)` slack is gone). Layout gives wrapping text the width it measured at, before taffy rounds boxes to whole pixels (`LayoutEngine::compute_with_text_widths`, kemalcalak/jian#15, harvested in `de-pen-loader/src/adapter/pages.rs`), so a `fill_container` text box can be fractional and the painter breaks where layout did (#202). The greedy algorithm itself is `de_editor_core::text_wrap::wrap_text_measured`, and layout runs it too: `de-pen-loader/src/painter_wrap_measure.rs` wraps jian's `SkiaMeasure` and, for wrapped text in one style and a simple script, counts lines with that function over jian-skia's `FontResolver` advances (the painter's measure, through the resolver `SkiaMeasure` itself uses), so `fit_content` heights hold exactly the painted lines; wrapped text at the default line height advances 1.2 × size per line there, like the painter. Mixed-style and complex-script text keeps Skia's paragraph breaks. Native Preview takes the same measure (`de_pen_loader::layout_measure_backend`). The CanvasKit web editor still sizes heights with jian's `EstimateBackend`. Unset text styles come from `de_editor_core::text_defaults` (14 px, 400, 1.2, `system-ui`), which the painter, the exports and the layout measure share.
- **Kerned text (#197)** — `FontResolver::measure_text` and `FontResolver::shape_run` (jian-skia `shaped_words.rs`) shape text with HarfBuzz word by word, Blink-style: words, single spaces and single CJK characters are shaped once per (typeface, size, skew) with unhinted, subpixel advances and cached with their glyphs (cleared on `font_generation`). Native `draw_text` paints the cached per-segment blobs `shape_run` builds, so paint and measure use one set of advances. CanvasKit mirrors it in `op_ck_bridge.js` (`shapeWord` / `kernedWidth` / `drawKerned`, paragraph shaper over a `TypefaceFontProvider` holding every registered face's bytes). Letter-spaced and justified lines place each glyph at the kerned advance of the text before it (`canvas_viewport_text::draw_slice`).
- **`RenderBackend::measure_text_weighted(text, font_size, weight)`** — every backend (`NativeBackend`, `WebBackend`, `NativeFrameBackend`) overrides this. Native keys its per-codepoint typeface cache on `(codepoint, weight)` and picks the face with CSS matching (below). Web measures through `measure_text_styled` with the weight. The trait default forwards to `measure_text` for the heuristic fallback.
- **Weight → face (#300)** — a family's face is picked by CSS font matching (CSS Fonts 4 §5.2; the rules live in jian-skia `font_match.rs`), so 500 on a Regular + Bold family (Arial) is Regular, as in Chrome. Native: jian-skia `font_match::match_family_style_css`, used by `FontResolver` instead of `FontMgr::match_family_style` (CoreText's descriptor match handed 500 the Bold face); Skia Paragraph already matched this way. CanvasKit: system families collect every Local Font Access face (`web_fonts.rs`, OS/2 style from `font_meta::parse_style`), and `opCkMatchFontFace` picks one; imported and bundled web families still hold one face.
- **Synthetic bold** — both native and web `draw_text` set `PaintStyle::StrokeAndFill` + `stroke_width = font_size * 0.06` for weights ≥ 600 when the picked face is lighter than 500 (`opCkSyntheticBold` on web), so the bundled single-weight Roboto-Regular paints heavy when the file asks for bold and a real Bold face is never stroked again. Natively a variable font is instanced on its `wght` axis instead (jian-skia `variable_weight.rs`, #197), so bundled VF faces (Inter, Manrope, …) paint their real bold; CanvasKit has no variation API and keeps the synthetic stroke.

## Icon coverage

`icons.rs` + `icons_data.rs` (sibling — keeps `icons.rs` under cap as the catalogue grows) cover ~75 lucide variants spanning chrome glyphs (Plus / Minus / Search / Settings / etc.) plus first-party `iconFontName` strings from `packages/pen-core/src/element-builders/` (`calendar`, `clock`, `map-pin`, `more-vertical`, `chevron-left`, `trending-up`/`-down`, `compass`, `refresh-cw`, `layout-dashboard`, `users`, `package`, `zap`, `sliders-horizontal`, `activity`, `loader`, `focus`, `chart-line`, `settings-2`, `arrow-right`, `check-circle`, `alert-triangle`, `alert-octagon`, `sticky-note`, `bar-chart-2`, `bold`/`italic`/`underline`/`strikethrough`, `shopping-cart`/`-bag`, `send`, `message-circle`, `rocket`, `menu`, `credit-card`, `x-circle`, `mail`, `smartphone`, `chrome`, `apple`, `user`). All d-strings copied verbatim from `node_modules/.bun/lucide-react@0.545.0/dist/esm/icons/*.js`.

`Icon::from_name(&str) -> Option<Icon>` resolves kebab-case glyph names plus common aliases (`back` / `forward` / `cart` / `bag` / `hamburger` / `card` / `cancel` / `house` / `chart-bar` / `like` / `team` / etc.). The unknown-name fallback strokes the canonical `FALLBACK_ICON_D` (`M12 12m-3 0a3 3 0 1 0 6 0a3 3 0 1 0 -6 0`) — a small centred dot, matching `pen-renderer/node-renderer.ts::FALLBACK_ICON_D` — so unsupported icons read as "unknown glyph" instead of a solid block.

`paint_icon_font_node_weighted(backend, family, name, weight, rect, fill)` (`icons_font_node.rs`, re-exported from `icons.rs`; `paint_icon_font_node` = weight 0) is the canvas entry point: scales the glyph's viewBox to `min(w, h)`, centres it, strokes at `(size / 24) * 2` widths to match lucide's 2 px reference stroke. The scene carries an icon's weight in `font_weight` (0 = unset).

**Icon families (#4).** `icon_family.rs` canonicalises `iconFontFamily` / `iconFontName` (case-insensitive, spaces / underscores as hyphens; `material-symbols` → `-outlined`, `ph` → `phosphor`) and resolves weight: phosphor snaps to its thin / light / regular / bold glyphs (the name suffixes still work), Material Symbols draws the weight-400 master plus a same-colour outline for 500–700, lucide / feather ignore it. `lookup_icon` applies the canonicalisation, so every consumer (canvas, HTML export, picker) agrees. Material Symbols (outlined / rounded / sharp, FILL 0) and phosphor (no duotone) live in two gzipped catalogs, `de-editor-ui/assets/iconify-catalog-{material-symbols,phosphor}.json.gz` (~2.5 MB together vs ~10 MB as JSON), handled by `icon_catalog_extended.rs`: embedded, and a family is inflated on first lookup. `icon_font.weight` (`IconFontNode.weight`, the text node's `FontWeight`: `700`, `"700"`, `"bold"`) persists the weight; `icon_font_to_payload` maps it to `font_weight` with the text mapping, clamped to 0..1000. A picker swap (`replace_selected_icon`) keeps it.

## Hover state across menus + panels

Every dropdown / sidebar / row list paints a per-row tint when the cursor is over it. State lives on `Document.ui` (or the appropriate sub-struct) and is updated by the host's `apply_cursor_move`:

| Surface                            | State                                                 | Tint                     |
| ---------------------------------- | ----------------------------------------------------- | ------------------------ |
| File menu (`file_menu.rs`)         | `Document.ui.file_menu_hover: Option<FileMenuChoice>` | `theme.muted` row wash   |
| Locale picker (`locale_picker.rs`) | `Document.ui.locale_picker_hover: Option<Locale>`     | `theme.muted`            |
| Shape picker (`shape_picker.rs`)   | `Document.ui.shape_picker_hover: Option<ShapeChoice>` | `theme.muted`            |
| Layer panel rows                   | `Document.ui.hovered_layer_id` / `hovered_page_index` | `theme.muted` row wash   |
| AgentSettings nav (sidebar tabs)   | `agent_settings.hover_nav: Option<AgentSettingsTab>`  | `theme.accent`           |
| AgentSettings Agents list          | `agent_settings.hover_agents_row: Option<usize>`      | `theme.muted` row wash   |
| Layer context menu                 | `layer_context_menu.hovered_row: Option<u8>`          | row highlight            |

Every host close path clears its respective hover state so reopening starts un-hovered.

## File-menu polish

- Action labels strip the trailing `…` (Open file / Save As / Export image — pure label, no Mac-convention ellipsis).
- Recent file rows truncate long file names with a CJK-aware `truncate_to_width` helper that reserves space for the age column on the right.
- Compact row metrics (`ROW_HEIGHT = 30`, `HEADER_HEIGHT = 22`, `PAD_Y = 6`, `MENU_WIDTH = 300`) — the menu reads tighter than the default 36/28/8/320.

## Open / Save / Export error dialogs

`persistence.rs::show_error_dialog` pops a native `rfd::MessageDialog` on every failed load / save / export with a bilingual (EN / ZH per `Document.ui.locale`) title + path + detail body. `OpenRecent` failures additionally prune the stale entry from `Document.ui.recent_files`.

## MCP server (`de-mcp`)

The **`de-mcp`** crate carries the MCP wire layer that mirrors the retired TS `packages/pen-mcp` server: a flat `de-mcp/src/*.rs` module set with `lib.rs` as the spine (types + `ToolRegistry` + `run_stdio*`). There is no `mcp/` subdirectory. A serde-free hand-rolled JSON-RPC parser keeps the wasm32 bundle small.

### Tool catalog

**180 static-schema tools** registered today. The authoritative list
is `de-host-services/src/mcp_serve/schemas.rs` — `TOOL_SCHEMAS`
(JSON inputSchemas; `DEBUG_TOOL_SCHEMAS` is gated out of the
production catalog) — plus the `register_tool!` calls in
`de-host-services/src/mcp_serve.rs`, guarded by an exact-count
assertion test in `mcp_serve/tests.rs`
(`tools_list_response_includes_all_registered_tools`). A further
**37 kit-component tools** (`insert_<component>`, one per built-in
UIKit component — 6 starter-kit + 31 shadcn) are appended dynamically
via `de_mcp::element_tools::insert_kit_component_tools` and ride
alongside the static schemas in the `tools/list` response. These 37
tools are what remains of the old TS element ecosystem — the ~188
`add_*` element-alias tools, their per-category builders/shards, and
the layered element manifest (`emit_elements`) are retired; callers
that need an arbitrary tree reach for `batch_design` instead.

**pen.dev tool names (#392).** `tools/list` closes with
`de_mcp::pen_dev_aliases::PEN_DEV_ALIAS_SCHEMAS` (six entries described
"pen.dev-compatible name for …"; kept out of `TOOL_SCHEMAS` so the in-app
agent never sees them). `parse_tool_call` resolves `read_skill` /
`get_app_state` / `get_style` / `save` / `import_library` to our tools and
renames pen.dev's arguments (`execute { input }`, `remove_library { id }`),
dropping a `.pen` `filePath`; `export_html` is a tool of its own
(`export_html_tool.rs`). A pathless `save` gets the bound file from the
transport (`mcp_serve/pen_dev_save.rs`; the live server learns it through
`McpLiveServer::set_document_path`). The table for users is in
`docs/guide/connect-agents.md`. **On each release, re-check pen.dev's tool
list** (docs.pencil.dev: AI Integration and the pen.dev CLI page) and add any
new name to the alias table, its schema, the docs table and
`mcp_serve/pen_dev_alias_tests.rs`. Known and not served yet: `comments`.

By category:

- **Read (18)** — `get_document_info` / `get_selection` / `get_node`
  / `get_node_children` / `get_node_parent` / `list_pages` /
  `list_variables` / `get_active_theme` / `list_components` /
  `get_component` / `snapshot_layout` / `get_canvas_bounds` /
  `find_node_by_name` / `count_nodes` / `list_node_kinds` /
  `get_history_depth` / `get_viewport` / `get_selection_set`.
  Each snapshots `Document` state at registration.
- **Node write (insert/update/delete/move/copy/replace)** —
  `de-mcp/src/write_tools.rs`.
- **Per-node attribute writers** — `set_node_rotation` / `_text` /
  `_corner_radius` / `_font_size` / `_font_weight` / `_stroke_hex` /
  `_stroke_width` / `_fill_hex` / `_name` (`de-mcp/src/node_attr_tools.rs`).
- **Selection / clipboard / canvas ops** — `set_selection` /
  `set_selection_set` / `toggle_node_selection` / `clear_selection`
  / `duplicate` / `delete` / `nudge` / `group` / `ungroup` /
  `reorder` / `align_selected` / `copy_selected` / `cut_selected`
  / `paste_clipboard` / `set_active_tool` / `set_viewport` /
  `set_node_hidden|locked|collapsed` / `undo` / `redo`
  (`de-mcp/src/selected_ops_tools.rs` + `de-mcp/src/component_tools.rs`).
- **Preview capture** — `capture_preview` (#156, `de-host-services/src/mcp_serve/capture_preview_tool.rs`):
  builds a headless `PreviewSession` from the registration snapshot, runs `screen` + `actions`
  (`tap` / `hover` / `navigate` / `back` / `wait`, each settling 400 ms; `de_preview_core::capture`
  drives the clock frame by frame like a host), waits `timeMs`, and returns a PNG of the shown screen
  root (or `nodeId`). The editor's own preview and the document are untouched. `entryNodeId` opens on the board holding that node, like the editor's selection (#223).
- **Preview screens** — `set_screen` (#223, `de-mcp/src/screen_tools.rs`): `nodeId` + `mode` mark / start / remove, the property panel's screen-marker writes (`de_editor_core::screen_marker_edit`), one `Batch` (one undo step).
- **Path booleans and path operations (#388)** — `boolean_op` (`nodeIds` +
  `union|subtract|intersect|exclude` + `mode: group|flatten`, default
  group), `flatten`, `outline_stroke`, `offset_path` (`offset`, `join`),
  `simplify_path` (`tolerance`), `reverse_path`
  (`de-host-services/src/mcp_serve/boolean_op_tool.rs`, one `PathTool`
  snapshot type for all six). Geometry is `de_path_ops` on the snapshot's
  scene; every write is one `EditorCommand::Path` (one undo step). A
  computed result (`PathCommand::Commit`) carries the predicted id and the
  snapshot's document revision, so a document edited since the snapshot
  rejects. Flatten / boolean flatten refuse a source holding children
  unless it is a group or boolean group (baked whole). See "Vector path
  operations (#388)" below.
- **Image generation (#10)** — `generate` (pen.dev `Generate`: `type` `ai` | `stock`, `nodeId`,
  `prompt` | `query`) and `get_generation_status` (`de-host-services/src/mcp_serve/generate_tool.rs`).
  Async: the call writes a `de:pending-image-<id>` image fill and returns; a worker in the
  process-global `de_host_services::generate_jobs::GenerateJobs` runs the user's own provider
  (`resolve_image_profile`: active Images-tab profile, else an OpenAI / Gemini chat key → `gpt-image-1`
  / `gemini-2.5-flash-image`, else a "configure a provider" error and no write). Hosts drain finished
  jobs into ordinary `PatchNodeData` writes computed against the current document: the live editor in
  `McpLiveServer::pump` (the jobs' listener wakes the UI thread), the file-backed `--mcp` /
  `--mcp-http` servers per request and after a bounded wait at session end (they load the user's
  saved provider settings). Failure removes the pending fill. `enrich_images` sends explicit
  `Generate` slots to the same provider and reports every slot (`slots`).
  #11 adds the frame types — `svg` (the first ready built-in chat agent writes SVG,
  `generate_jobs/svg_llm.rs`) and `vectorize-image` (local `vtracer`, `generate_jobs/vectorize.rs`):
  the call marks the frame `placeholder: true`, the landing imports the SVG through
  `de_editor_core::svg_import::svg_nodes_fitted` (fitted to the frame, no 400 px cap) as one
  `InsertSubtree` + flag clear — and the background transforms (`remove-background` /
  `replace-background`, `generate_jobs/image_edit.rs`): provider image edits (OpenAI `images/edits`
  with `background: transparent`; Gemini edit + local green chroma key, since Gemini has no alpha;
  Replicate / Atlas refused at call time) returning a pending url; a failed edit rewrites it back to
  the source (`LandingTarget::Edit`). Sources (`imageUrl` already in the document, or
  `sourceNodeId`) are checked against pen.dev's JPEG/PNG/WEBP, 16 MB, 256-4096 px limits (vectorize
  from 16 px). Artwork is checked on the worker (`svg_llm::check_artwork`: at least one, at most
  5,000 nodes).
- **Pages + components** — `add_page` / `rename_page` /
  `delete_page` / `duplicate_page` / `reorder_page` /
  `set_active_page` / `create_component`
  / `delete_component` / `rename_component` (`de-mcp/src/component_tools.rs`);
  instances `instantiate_component` / `detach_instance` / `swap_instance` /
  `list_instances` (`de-mcp/src/instance_tools.rs`, #365); properties
  `upsert_component_property` / `remove_component_property`
  (`de-mcp/src/component_property_tools.rs`, #367); sets
  `create_component_set` / `add_variant` / `add_variant_axis` /
  `rename_variant_axis` / `rename_variant_value` / `remove_variant_value` /
  `set_instance_variant` (`de-mcp/src/component_set_tools.rs`, #368).
- **Variables + themes** — `set_variable_color|number|string|boolean`
  / `create_variable` / `delete_variable` / `rename_variable` /
  `set_active_axis_value` / `cycle_active_axis_value`
  (`de-mcp/src/scalar_vars.rs` + `de-mcp/src/component_tools.rs`).
- **Batch design** — `batch_design` / `design_skeleton` /
  `design_content` / `design_refine` (`de-mcp/src/batch_design.rs`).
  `batch_design` accepts exactly one of `nodes_json` (a flat
  descriptor array), `operations` (the insert-only `I(parent, node)`
  program DSL), or `script` — a JavaScript program sandboxed through
  `de_mcp::script_runner` (feature `script`, native-only; 64 MiB
  memory / 2 s wall-clock / 4096 recorded-line / 256 KiB source-size
  limits) whose only effect is calling `I(parent, node)` to emit the
  same program. The orchestrator's subagents share this exact runner:
  script-gen (a real JS program driving `I(...)`) is THE generation
  protocol on every subagent rung. The reduced-complexity /
  minimal-skills retry rungs only narrow the loaded skill set; they do
  not switch output protocol. `parse_nodes` remains available for the
  separate modify/chat paths that still consume flat node JSON.

Read tools snapshot `Document` state at registration time. Write tools stay `&self`: they validate args and return `ToolOutcome::OkWithCommand(result, command)` for the host to apply via `Document::apply_mcp_command(command)`. The apply path follows pre-validate-then-mutate discipline (id space, target existence, geometry, hex, container-children consent) so a bad arg never leaves the document half-mutated.

**Returned paths (#408).** Tools return paths through `de_util::display_path`: on Windows `canonicalize` gives verbatim paths (`\\?\C:\…`), which many programs do not take; the helper drops the prefix where the plain form names the same file (dunce's rules). `browser_live::resolve_page_url` reads document folders through it too.

**New page roots are placed before apply (#37).** `mcp_serve::process_message_with_write_applier` (and its `process_message_with_applier` wrapper) passes each write command through `de_mcp::root_placement::place_new_roots`, so every MCP transport (stdio, live UI, snapshot ingest, `filePath`) applies the same result. For the content tools `places_new_roots` lists, the command is tried on a narrowed copy, the roots it created are measured with the `snapshot_layout` layout, and `de_editor_core::root_placement` decides: a root without x/y goes right of the page content (`ROOT_GAP`, top-aligned), positioned roots move as a group only when one overlaps an existing root (`allowOverlap: true` keeps them), and every new root comes to the front (index 0). Nodes moved to the root (`M()`) and roots replaced in place (`R()`) are not new. The command becomes one `Batch` of the insert plus `UpdateNode` / `MoveNode`, so it undoes in one step. The live UI thread applies `McpWrite::unplaced` instead when its document revision moved on after the connection's snapshot, because the placement names nodes by predicted ids. Duplicate / paste, `use_scene_template`, page tools and parented inserts are untouched. The in-app design agent (`de-chat-agent`) does not run this yet, which is why the `allowOverlap` property and the placement note are added only to what the MCP host serves (`tools/list` and `ToolSearch`, via `advertise_root_placement`), not to the shared `TOOL_SCHEMAS`.

**Agent pages, boards and follow (#264, #270).** MCP `add_page` without `children` makes an empty page (the canvas's blank starter frame is for a person). A generated root frame takes the place of an empty root frame only when that frame carries the starter's name or none (`de_editor_core::blank_starter::is_replaceable_starter_frame`, shared by the core subtree insert and the `batch_design` program path); a named empty board stays. `execute` places new roots too. On the desktop the live pump hands the host the page root a content tool just added (`McpLiveServer::take_follow_target`, pages matched by id); the host switches to its page and brings it into view when it is off screen, keeping the zoom unless it does not fit (`host_overlay_geometry::reveal_node`). The web canvas has no live pump, so nothing follows there.

**Write checks (#265–#268).** Insert payloads pass `batch_design_normalize::prepare_insert_payload` after normalization: a path's pen.dev `geometry` becomes `d`, a path with neither `d` nor `anchors` (nor `iconId`) is refused with an error naming `d`, and an image node `src` / image fill `url` written as an absolute path or `file://` url is read once and embedded as a `data:` url (`de_mcp::local_image`; patches through `inline_local_images_in_patch`). de-mcp does no file IO: the desktop binary installs the reader (`de_host_services::local_image_reader`, 16 MB cap), and anywhere without one the write fails with an error naming the url. A `batch_design` script's low-contrast text or icon colour is kept and reported in `warnings` (the prelude's `__note`, `run_script_to_program_with_notes`), never repainted. The MCP host's `batch_design` (`with_overlap_warnings`) also warns about overlapping siblings the write creates (`de-mcp/src/layout_overlaps.rs`: one side visible text, no non-text box holding the other whole, the orchestrator's text-collision thresholds; `allowOverlap: true` skips it); the in-app agent's registry leaves it off.

**Animation writes and loads (#351).** Keyframe `values` are a free map, so every write is checked with the loader's own rules (jian `motion::validate_keyframes`): `de_editor_core::motion_guard::prepare_command` runs first in `apply_with_allocator` (exhaustive over `EditorCommand`; a payload it refuses returns `Ok(false)`), expanding the `scale` alias to `scaleX` + `scaleY` (an explicit axis wins) and refusing unknown properties and broken offsets. MCP tools run the same check earlier for a readable error (`prepare_insert_payload`, rich `update_node` patches, instance-descendant updates, `copy_node` / `C()` / `K()` overrides, `upsert_component` / `upsert_screen`). The loader never refuses a document over motion: jian `motion_repair::repair_document` (compat loader, de-pen-loader's fast and deep paths) expands the alias, drops an unknown property or an animation with broken offsets, and reports each drop as a `LoadWarning` naming the node (`is_motion_repair`). Desktop open lists them in the import-losses dialog, web open in a Warn toast (`DocumentLoadReport::motion_repairs`, `IngestedDoc::motion_repairs`), since a save makes the loss permanent.

**HTML slide decks import as boards (#244).** `de_html::deck` finds a deck in an imported page (`aria-roledescription="slide"` outside a carousel, `@media print` page breaks read from the raw inline CSS by `deck_print.rs`, or a run of sibling `section` / `.slide` elements outside a carousel that a player toggles off screen or that share one px size; two or more; `opacity: 0` scroll-reveal sections and print breaks that are not content siblings do not count). `deck_visibility.rs` shows the slides a player keeps hidden by adding the state class it would (`on`, `active`, `current`, …, else an inline style), and each slide maps through `map_element_scoped` with its real ancestors to its own top-level board: its own px size or its stage's, document order, `DECK_COLUMNS` per row, `DECK_GAP` apart, nothing outside the slides. Every import path gets this (file import, `import_html`, `import_html_url`, CLI), and since a page's top-level frames are its slides, `export_deck` exports the result. Imported children resolve against their parent's content box and absolute ones against the positioned ancestor's padding box (`mapper_box::enter_box`). An absolute child pinned by `bottom` / `right` on an axis where its positioned ancestor's or its own size is only known after layout (a `flex: 1` slide body) moves into an `Anchor` frame (`mapper_anchor.rs`: `role: overlay`, fill both ways, `justifyContent` / `alignItems` end, insets as padding); Jian keeps `fill_container` on such absolute children (kemalcalak/jian#19). `import_html` / `import_html_url` take `viewportWidth` (CLI `--viewport-width`), a body declaring a px width keeps it, and the x/y offset moves every root. `import_html_url` refuses Claude artifact links (`claude.ai/artifact/<id>`, `de-host-services/src/claude_artifact.rs`) at once with the saved-HTML route: the link is a script shell whose `*.claudeusercontent.com` content claude.ai serves only to a regular browser, not the headless one the importer could drive; the saved HTML imports through the file import, decks included.

**Resolved reads and clipping (#169), pen.dev's `Get` options.** `read_nodes` takes `resolveVariables` (computed values under the active theme, `variables_resolve::resolve_roots_for_canvas`), `resolveInstances` (refs expanded by the canvas expander, `de_editor_core::instance_path::expand_instances_with_paths`, which renames the virtual `ref__child` ids to `ref/child` paths) and `includePathGeometry` (path `d` / `anchors` are omitted by default); `nodeIds` also takes an instance path. Writes: `cmd_update_node` / `cmd_patch_node_data` route a two-segment `instance/child` id as an instance override (`apply_instance_override`, the property panel's route); `update_node` and `batch_design` `U()` / `R()` / `I()` take any instance path, nested ones included, through `EditInstanceDescendant` (#166). Structural patch keys are refused. `snapshot_layout` entries carry `problems: "partially clipped" | "fully clipped"` against the intersection of their `clipContent` ancestors' boxes (`de-mcp/src/layout_problems.rs`), plus `overlaps <id>` for each sibling they cover (#265, `layout_overlaps.rs`), comma-joined.

**`execute`: read and write in one script (#168).** pen.dev's `execute` API over the QuickJS runtime `batch_design(script)` already embeds (`rquickjs`, feature `script`, native-only, so wasm builds are untouched; the same 64 MiB memory and 256 KiB source limits, a 10 s budget). `de-mcp/src/script_execute.rs` is the spine (tool, `ScriptRenderer` trait, result), `script_execute_session.rs` the host calls, `script_execute_tree.rs` the visitor tree (`ctx.bounds` parent-relative from the `snapshot_layout` layout, `ctx.problems` from `layout_problems.rs`), `script_execute_prelude.rs` the JS API. Writes go one by one through the `batch_design` DSL executor (`batch_program::execute_line` on a `ProgramCtx`), so reads see them and ids are the ones the host assigns; the recorded commands ship as one `EditorCommand::Batch` (one undo step). A throw, a caught failed write or the time limit returns an error and applies nothing. `TakeScreenshot` / `Export` record a copy of the state and render after success through `de-host-services/src/mcp_serve/execute_tool.rs` (images ride `ToolOutcome::OkJsonWithImages`, `ToolResponse::Ok.images`). `execute` writes verbatim (no write repairs) and is MCP-only: the in-app design agent's tool set is unchanged (#199). Guide: `get_guidelines` topic `execute` (`de-ai-skills/skills/knowledge/execute-script.md`).

**Repairs and finalize touch only generated work (#107, #116).** A `de_editor_core::write_scope::WriteBaseline` captured before a write (or before a whole design-agent run) diffs into a `WriteScope`: roots created, roots extended, nodes created or changed. Bare-MCP writes (`mcp_serve::write_repairs`) and each design-agent `batch_design` repair only that scope; the agent's finalize and unfilled-screen marking (`de_orchestrator::agent_run_finalize`, used by the desktop session, its teardown backstop and `run_design_agent`) and file-mode auto-finalize cover only the roots the run or session created, through `de_orchestrator::loop_finalize_scoped`. Boards a person made or imported next to them stay as authored. Imports are a person's content too: every `import_*` tool and `browser` write verbatim (`write_repairs::writes_verbatim`), so they get no write repairs and never arm auto-finalize (#299). An explicit `finalize_design` call still finalizes the whole page.

`McpCommand::ReplaceNode.drop_children: bool` is a destructive-swap guard — replacing a container without explicit `drop_children=true` is refused at apply time so a Frame / Group can't silently lose its subtree.

### Wire-format hardening

`de-mcp/src/parser.rs::parse_tool_call` accepts both the real MCP `tools/call` envelope and the legacy direct-method shape. Multiple stop-gates baked in:

- **Structured args reject the parse.** `parse_flat_object_body` returns `None` on `{` or `[` for any value; `parse_tool_call` propagates that through a tri-state (`ParamsResult::Missing` / `Body` / `Malformed`). No scalar tool ever sees an object or array as a string-typed arg — earlier sentinel approaches were dropped because a literal `{...}` could collide with a real variable name.
- **`arguments` field is a top-level walker.** `arguments_field` iterates top-level key/value pairs in the params body so a nested `meta.arguments` can't shadow the real top-level field, and `"name":"arguments"` doesn't false-positive.
- **No client hangs on parse failure.** `run_stdio_with_applier` recovers the JSON-RPC `id` via `parser::extract_request_id` and writes a typed `ToolErrorCode::InvalidArgument` response so the client correlates + fails fast. Id-less lines drop silently — nothing to correlate against.
- **Read-only path refuses write tools.** `run_stdio` (no applier) demotes any `OkWithCommand` response to `ToolErrorCode::Internal`; clients can't see a "wrote: true" for an unapplied mutation.

### File layout

All paths below are `de-mcp/src/` — flat, no subdirectory:

```
lib.rs                       Spine: types + ToolRegistry + run_stdio*
json_serializer.rs           JSON-RPC wire serializer (response_to_json + helpers)
parser.rs                    Wire parse — tri-state arguments_field, top-level walker
tools.rs                     Core read tools
read_tools.rs / read_nodes.rs / extra_read_tools.rs / read_tools_extra.rs
                             Read-tool families carved off tools.rs at the 800-cap
write_tools.rs               Core node write tools (insert/update/delete/move/copy/replace)
write_tools_import_svg.rs    SVG import arm of write_tools
write_tools_variables.rs     Variable-write arm of write_tools
node_attr_tools.rs           Per-node attribute writers (rotation/text/font/stroke/fill/name)
selected_ops_tools.rs        Selection ops (dup/delete/nudge/group/align/clipboard)
component_tools.rs           Components + selection/viewport/flag/tool/undo tools
page_tools.rs                Page CRUD tools
batch_design.rs              BatchDesign tool + hand-rolled nodes_json parser
batch_design_{dsl,normalize,fill_normalize,result,wire}.rs
                             The batch_design DSL, normalizers, and wire shapes
batch_program*.rs            The `I(parent, node)` program DSL: parse / resolve / exec
batch_program_error.rs       `ProgramError` (typed InvalidValue / ValueOutOfRange variants)
batch_layered.rs             Layered design workflow
batch_layered_guidelines.rs  Its guideline text (split off at the cap)
scalar_vars.rs               Scalar + Color variables + create/delete/rename_variable
script_runner.rs             Sandboxed JS runner behind `batch_design { script }`
script_execute*.rs           The `execute` tool: read + write script, one undo step
element_tools.rs             insert_<component> kit-component tools
*_tests.rs                   Per-module sibling test files (800-line cap convention)
mcp_tests.rs                 Cross-cutting: stdio dispatch, parser invariants
```

### Host wiring

`design-editor --mcp <path>` (`crates/de-host-services/src/mcp_serve.rs`, dispatched by the desktop binary via `de_host_services::cli_modes`) runs a JSON-RPC stdio MCP server backed by the .de file at `<path>`. External CLIs (Claude Code / Codex / OpenCode / Kiro / Copilot / Antigravity / Grok Build) spawn the binary in this mode to drive the Rust editor. The module is itself a spine over `mcp_serve/` siblings: `schemas.rs` (the `TOOL_SCHEMAS` catalog), `wire.rs`, `sniff.rs` (top-level method / id sniffing), `error.rs` (`McpServeError`, which separates protocol faults from socket failures), `file_path.rs`, `doc_sync.rs`, and the export / screenshot tool arms.

- Handshake: `initialize` returns protocol version + capabilities + serverInfo; `tools/list` enumerates the full catalog with JSON inputSchemas; `notifications/initialized` + `ping` handled inline.
- Per-call lifecycle: re-build the `ToolRegistry` against the live document (so read-tool snapshots reflect prior writes) → dispatch through `run_stdio_with_applier` → applier closure mutates the doc + saves to disk on each successful write.
- Top-level method / id sniffing uses the same key-walker discipline as the wire parser so nested keys can't shadow the real top-level fields.
- `tools/list` never touches the document (#406): the kit tools come from a `de_mcp::element_tools::KitToolCatalog` (each kit component's id + name), and `mcp_serve::tools_list_response_for` serves the serialized `tools` array from a per-process cache keyed by (catalog, debug gate). The live desktop server (`mcp_live`) answers it before its state lock from the catalog the UI pump last published (`LiveUiSide::pumped`, republished when `ui_kits` change); stdio / file-backed servers build the catalog from their state and hit the same cache.
- The live server does not hold a client for a minute (#406, `mcp_live/live_shared.rs`). Reads wait at most `UI_BUSY_WAIT` (2 s) for the UI thread; a miss marks the UI stalled, so later reads wait `UI_STALLED_WAIT` (250 ms) until the next pump, and abandoned snapshots are skipped (#350) and counted in a log line when the UI comes back. The state lock records its holder, waits at most `STATE_LOCK_WAIT` (10 s) on a condvar, and the accept loop's watchdog logs a hold past `LOCK_HOLD_WARN` (30 s) with its tool and request number. A JSON-RPC call is then answered with a `-32000` error carrying `data.reason` (`editor-busy` / `request-in-progress`) and `data.retryAfterMs`; the REST routes (document sync, snapshot import) answer 503 with their usual `{ok,error}` body. Writes wait 15 s, but `set_active_page` is not queued while the UI is known to be stuck. A write is never reported as rejected while it can still land (#503, `mcp_live/write_claim.rs`): the pump and the connection race for one `WriteClaim`, so past the 15 s a write the UI has not started is withdrawn (`editor-busy`, retry) and one it has started is waited for 30 s more, then answered `data.reason` `write-in-progress` with no `retryAfterMs`. Every live reply is written after the lock is released.
- **Export jobs (#280).** `export_frames` and `export_deck` run through `de_host_services::export_jobs::ExportJobs` (one worker thread per process, one export at a time, a `SharedState` handle that is dropped after layout), so a client timeout never leaves an unknown export. Arguments `exportId` and `wait: false` are optional; a plain call blocks as before and its reply only gained `exportId`, `state`, `manifest` (`mcp_serve/export_job_tools.rs`). The record is an append-only journal, `<output folder>/.de-export/<id>.jsonl` (`export_jobs/journal.rs`: spec, source hash, one line per outcome, done, superseded), the only source of truth: `status` reads it in every case. An OS lock on `<id>.lock` marks the running process, so an unfinished, unlocked journal is `interrupted`; the lock file stays until the export is pruned (never unlink it on release). A run that cannot go on (another process has the files, the record cannot be written) writes no end, so the same id can retry, and `status` carries the reason as `error`. `<id>.manifest.json` is renamed into place only after every file was closed and checked on disk; an export over the same files removes the earlier manifest first (`stale`). The same id joins, returns the recorded result, or (interrupted, same document hash and page) writes only what never landed; other arguments, another document or a stale export are refused, and a `partial` one never runs again. `get_export_status` needs no document: the live server answers it before the state lock (`export_job_tools::answer`). The CLI makes the id itself, starts with `wait: false` and polls (`de-cli/src/export_follow.rs`); `de export-status` attaches; a `partial` or `failed` export exits 1 with its report still on stdout. Desktop File ▸ Export does not use jobs.

### Pending

- A real JSON Node parser would unlock `replace_node`'s subtree path + grow batch_design / design_skeleton beyond leaf-only.
- Per-phase apply semantics for the design\_\* workflow (e.g. design_refine emitting UpdateNode batches against existing nodes instead of fresh inserts).
- HttpServer / streamable-http MCP transport (lifecycle scaffold exists in `chat_http_server.rs`; wire protocol unverified).

## AI chat (real provider integration)

The floating chat panel (`widgets/ai_chat_panel.rs`) is wired to
real CLI agents, not a stub:

- `ChatState::begin_send` (shell-core `document/chat.rs`) — the
  native send path: pushes the user message + an empty assistant
  bubble, raises `chat.pending_send`.
- `ChatProvider` (shell-core `chat_provider.rs`) is the
  transport-free trait; real impls live desktop-side:
  `chat_runtime.rs` (`BuiltInProvider`, agent-rs), `chat_claude.rs`
  (`ClaudeCodeProvider`, `anthropic-agent-sdk`), `chat_subprocess.rs`
  (`SubprocessProvider` for Codex/Antigravity/Grok Build),
  `chat_copilot.rs`, `chat_http_server.rs` (OpenCode).
- `chat_session.rs` — `ChatSession` runs a turn on a worker thread
  (`ChatProvider::send` is a blocking iterator). `launch_if_pending`
  drains `pending_send` → `provider_for_agent(chat_selected_agent)`;
  `pump` streams deltas into the transcript each frame. The winit
  loop wakes ~30 fps while a turn runs.
- Model chip — the chat panel's bottom-left chip shows the selected
  agent (`AgentProvider::name`); clicking it cycles
  `ui.chat_selected_agent` through `agent_settings.connected` via
  `Document::cycle_chat_agent` (`AIChatHit::CycleModel`).
- Codex / OpenCode have no `ChatProvider` bridge yet — selecting
  them writes an explicit `error: … not wired yet` into the
  transcript rather than silently rerouting to another agent.

## Headless design agent (`de agent`, #397)

`de_host_services::design_agent_run` is the ONE headless design-agent engine: MCP `run_design_agent` (`mcp_serve/design_agent_run_tool.rs`, now only argument parsing + saved-provider choice) and the `de agent` CLI both call `run_design_agent(state, &DesignAgentRun, RunControl)`. It runs the builtin provider's tool loop (`ConfiguredBuiltinProvider` + `design_tool_defs` + `with_loop_finalize`) on a clone of the document through `HeadlessDesignExecutor` (`design_agent_run_executor.rs`) and returns one landing `EditorCommand::Batch` plus a `DesignAgentRunReport`, or a typed `DesignAgentRunError` (`design_agent_run_error.rs`) and no command. `RunControl` carries a cancel flag (polled every 100 ms by the drain), a per-delta progress callback and an optional `UsageMeter`. Token use: the SSE collectors read Anthropic `message_start` / `message_delta` and an OpenAI-compatible `usage` chunk into `de_ai::chat_usage::TokenUsage`. The OpenAI-compatible loop asks for that chunk with `stream_options.include_usage` (#446, `chat_agent_loop/openai_stream_usage.rs`): until a request carrying the field has succeeded in the run, a 400 / 422 is retried once without it (a failed retry reports the original refusal), and a successful retry is remembered per process for that URL + model so later requests skip the field; `AgentLoopConfig::usage` adds every request (refused ones as zero-token requests) to the run's meter (`ConfiguredBuiltinProvider::with_usage_meter`); counts stay `None` when the provider sent none. The in-app chat's built-in (API-key) route passes a meter too (#398, see "Chat context").

CLI side (`crates/de-cli/src/agent_*.rs`, dispatched in `main` before the generic parser): `agent_args` (own argv parser, `-p`), `agent_tasks` (YAML / JSON tasks file via `serde-saphyr`, `deny_unknown_fields`, task > flags > file `defaults`; `check_plan` refuses duplicate `out`s and overlapping export folders by `agent_paths::path_key`: absolute, `..` resolved, Windows `\\?\` prefix dropped, NFC on macOS, case-folded on macOS / Windows; lexical, so symlinks, UNC vs mapped drives and case-insensitive Linux disks are documented misses), `agent_task` (shared checks: portable task names, the engine's 32 KiB prompt limit, export folder `<root>/<task name>`), `agent_provider` (saved providers through the read-only `settings_io::read_builtin_agents`, or an unsaved one from `DE_AGENT_API_KEY` etc.; keys never on argv or in output), `agent_runner` (load → engine → `state.apply` → atomic save → `headless_export::export_document`; typed `TaskError` in `agent_runner_error.rs`; statuses ok / failed / cancelled / interrupted; `--parallel N` worker threads, at most 16, sharing the builtin HTTP pacer in `de-chat-agent/src/backoff.rs`), `agent_report` (`--json`, report `version` 1), `agent_progress` (stderr). Exit 0 / 1 (a task failed) / 2 (usage, tasks file or provider setup, nothing ran) / 130 (Ctrl+C via `signal-hook` cut a task short; `--out` untouched unless it was already saved). Provider errors never print a value that may be a secret (`agent_provider_error.rs`: base URL, the `--api-key-env` value (only its length), serde's quoted settings values), and `--list-providers --json` shows base URLs without user info, query or fragment (`redact_url`). All of it sits behind de-cli's default `agent` feature, which links `de-host-services` (skia raster, no GL; the release `de` grows from ~10 to ~62 MiB). Releases build it (the release script compiles de-cli together with `de-host-desktop`, so `pinned-skia-binaries` unifies); `--no-default-features` gives a slim `de` whose `de agent` prints that it is not in this build and exits 2. CI lints that slim build (`cargo clippy -p de-cli --no-default-features`), and `tests/agent_cli.rs` is `cfg(feature = "agent")`. Integration tests (`crates/de-cli/tests/agent_cli.rs`) run the binary against a loopback Anthropic-wire fake provider (`tests/agent_cli/fake_provider.rs`: `<<frame:Name>>`, `<<fail>>`, `<<hang>>` prompt markers). User docs: `docs/guide/cli.md#headless-design-agent`.

## Chat context: `@`-mentions, attachments, `/` skills, usage, notes, permissions and the context panel (#398)

- Typing `@` (at the draft start or after whitespace, so an email address
  never triggers it) opens a popup above the composer card ranked by the
  command palette's `fuzzy_score`: the canvas selection first, then pages,
  layers on every page, components, variables and files in the document's
  folder. State and transitions are core (`de-editor-core/src/chat_mentions/`):
  `ChatState::{pending_mentions, mention_popup, mention_dismissed_at}`, the
  shared file list on `ChatSessions::project_files`. The host calls
  `WidgetHostNative::sync_chat_mentions` once per redraw (it hashes the
  draft and allocates only when the draft, the staged mentions or the
  `@query` moved); opening the popup asks its
  `ProjectFileSource` for the folder. The desktop's
  `de_host_services::chat_mention_scan::ProjectFileScanner` answers from a
  10 s cache and lists on a worker thread (never the UI thread; bounded:
  2000 files, 400 folders, 4 levels, hidden / dependency / build folders and
  symlinks skipped). A document saved in the home folder (or above it) is
  listed one level deep, and a cut listing raises `chat.mention.scanLimited`
  once per folder.
- Up / Down / Tab / Enter belong to the popup while it has rows; Escape
  dismisses it until the caret leaves that `@` token. A pick writes
  `@Label ` and stages a `ChatMention` keyed by id (a page by its page id,
  not its index). Matching is by identity (`chat_mentions::identity`): a
  second target with a staged name is written `@Name#2`, a token only counts
  whole (end of text, whitespace or punctuation in any script after it:
  letters and digits, `#`, `-`, `_` and `/` continue it) and longer tokens
  claim their span first, so `@Hero` never matches inside `@Hero card`.
  Deleting a token unstages exactly that mention.
- At launch (`chat_session_launch.rs`, `take_turn_mentions`) the staged
  mentions resolve to compact summaries (`chat_mentions::summary` for
  document items, capped at 1200 chars;
  `chat_mention_context::summarize_project_file` for files: an 80-line /
  4000-char excerpt, binaries described, paths outside the folder refused)
  and are appended to the provider-bound text as a "Referenced context"
  block. A file is read on a worker as soon as it is staged
  (`chat_mention_prefetch::MentionFileReader` into
  `ProjectFiles::summaries`); a send waits while a read runs, so the UI
  thread never reads a mentioned file. The keyword gates (`classify_intent`, direct-modify,
  append detection, scenario stamp, the CLI route's intent classifier and
  `build_modify_plan`'s target pick) read `routing_text` — what the user
  typed — so a mentioned layer's name cannot steer routing. The modify
  plan's message gets the context block appended once, after the plan.
- The "+" menu's Context row opens `ai_chat_context_panel`:
  document, selection, mentions and attachments (`chat_context::chat_context_rows`,
  built only while the panel is open), each staged item with a ✕.
- Attachments: the "+" menu's Attach row opens a picker for images and
  text files, a file dropped on the chat panel is staged instead of imported,
  and a paste stages copied files (the clipboard's file list wins over its
  text and icon image), a pasted image, or a pasted `file://` URL to an
  attachable file (`file:///C:/…` on Windows); a plain pasted path stays
  text and is never looked up on the UI thread. Files are queued
  (desktop `chat_attachment::AttachmentLoads::queue`, only as many as fit
  under `MAX_ATTACHMENTS` minus staged and in-flight, the rest refused with
  one `full` toast), read as one batch per drop or paste on one worker in
  the given order, and staged on the tab they were started for
  (`ChatState::tab_id`, `ChatSessions::tab_by_id_mut`); refusals are Warn toasts
  (`chat.attach.unsupported` / `tooLarge {{size}}` / `readFailed` / `full
  {{count}}`, limits passed as placeholders). While a file is dragged over
  the chat, `ChatSessions::file_drop_hover` swaps the canvas drop overlay
  for the chat's own indicator (`file_drop_overlay::paint_chat_drop_indicator`).
  Reading, the `is_file` check and the size rule are
  `de_host_services::chat_attachment_load`, whose `ATTACHMENT_TYPES` is the
  one extension → MIME table (picker filters and
  `chat_attachment::media_type_for_path` read it). At launch
  (`chat_session_launch_context::compose_turn_text`, which also resolves the
  mentions) `chat_attachment_prepare::prepare_turn_attachments` keeps raster
  images as attachments when the model sees images (`model_sees_images`: CLI
  and ACP agents yes, built-in models per
  `de_chat_agent::chat_agent_context::model_supports_inline_images`) and
  turns text files (the shared `chat_text_excerpt` cut), SVG and images a
  text-only model cannot see into an "Attached files" caption block.
- User skills (`/`): `de_ai_skills::user_skills` loads `SKILL.md` files
  (`<name>/SKILL.md` or `<name>.md`; front matter `name` + `description`,
  the built-in format's `phase` / `trigger` optional, no `phase` reads as
  `generation`) from `<document folder>/.design-editor/skills/` then
  `<config dir>/skills/` (`de_host_services::chat_skill_context`): project
  beats user (`shadows_user`); a symlink that resolves outside its folder is
  refused (`OutsideFolder`); a broken file is a typed `UserSkillError` next
  to the skills that loaded (logged; listing it in Settings is #338; past
  200 files a folder reports `TooManySkills`). Listing reads front matter
  only (`load_user_skills`); the instructions are read at use
  (`read_skill_body`, which checks again that the file is inside its
  folder, at most 64 KiB without reading past it, valid and still the
  listed name). `/` at the draft start or after whitespace opens the same
  popup with the skills (`MentionKind::Skill`, `SKILL_TRIGGER`; a path such
  as `docs/brief` never triggers it, `@docs/brief` stays a file mention);
  an empty list names both folders. Listing runs on a worker
  (`ChatSkillScanner`, core seam `SkillListSource`, 2 s cache; tests build
  it with `with_folders`) when a `/` popup opens or the project folder
  changes (`ChatSkills::listed_for`, a `SkillsListedFor`), so a new skill
  needs no restart; each row's tag says where it comes from and what it
  hides (`SkillOption::tag_key`, `chat.skill.*`). A skill named like a
  built-in skill replaces it in routing: the scanner installs it through
  `de_ai_skills::loader::set_skill_overrides` on the UI side, only for the
  listing of the folder last asked for (a late listing for a folder left
  behind is dropped), and `resolve_skills` swaps it in for the built-in (in
  the phases it declares, else the built-in's). Project skills that replace
  built-in skills apply (a deliberate choice: a project may set its own
  design rules), but the first listing of each project folder that has any
  raises one notice naming them (`chat.skill.overridesApplied`), so opening
  an untrusted repository never changes the agent silently. A staged
  `/skill` is read on a worker (`chat_mention_prefetch`, into
  `ChatSkills::instructions`; the send waits for it); its description and
  instructions (cut at 12 000 chars, all picked skills together at 24 000,
  with a `chat.skill.cut` notice) go into the turn's context block.
- Tokens and cost: `TokenUsage` also keeps cache reads / writes (Anthropic
  `cache_read_input_tokens` / `cache_creation_input_tokens` incl. the 1 h
  part, OpenAI `prompt_tokens_details.cached_tokens`), still folded into
  `input_tokens`. `de_ai::model_pricing` is the price table: Anthropic
  first-party list prices recorded 2026-11-03 (source and update rule in its
  module docs, every row pinned by a test); `first_party_price` prices only a
  model served by `api.anthropic.com`, an unknown model or a proxy gets
  `None`, and a request that read from the cache on a model without a
  published cache-read price is not priced either (cache writes are priced
  from the input price); a request that reported no usage at all (refused)
  costs a known $0. A `UsageMeter::with_price` prices
  each request as it records it (so a per-request tier such as Haiku 5.5's
  long prompts is right) and its total cost is `None` once any request could
  not be priced. The built-in chat route and the design-agent loop build
  that meter (`turn_usage_meter`, through `builtin_provider_with_tools` /
  `builtin_provider_with_design_tools`), `ChatSession::with_usage_meter` keeps it,
  and `pump` writes `ChatSession::usage()` onto the reply as
  `ChatMessage::usage` (`TurnUsage`, cost in nano-USD so the message stays
  `Eq`) when the turn ends. The context panel shows the last reply and the
  chat's total (`chat_usage_label`: "12.4k in · 830 out · $0.041", tokens
  only without a price). Agent CLIs
  (#463, `de_host_services::chat_cli_usage`, which names the source of each
  format): the launch path makes one unpriced meter per chat turn and hands it
  to every provider the turn uses (classifier, chat, modify, design; an
  API-key model's direct modify turn gets its priced `turn_usage_meter` from
  `direct_modify_provider`). Each CLI
  run opens a `RunUsage` in it, whose latest total replaces the one before, so
  running counts and a final total are never added together, and a stopped run
  keeps what it had reported. Claude Code: `stream_event` usage per message id,
  replaced by the `result`'s `modelUsage` (subagents included; `usage` when it
  is empty; a crash's zeroed result is ignored), with `total_cost_usd` only
  when the init message's `apiKeySource` names an API key (a subscription's
  figure is a list-price estimate) and `ANTHROPIC_BASE_URL` is unset or
  Anthropic's own (`model_pricing::is_first_party_url`). Codex: `turn.completed`, tokens only.
  OpenCode: assistant messages' `tokens` / `cost` (0 means no price). Copilot:
  `assistant.usage` per model call, tokens only. Grok Build, Antigravity,
  DeepSeek Harness and ACP agents show nothing: their output has no confirmed
  usage format.
- Send to agent: the layer menu's first row on a note / context / prompt
  annotation (`LayerContextAction::SendToAgent`, offered only when
  `EditorState::is_annotation`) runs `send_annotation_to_agent`
  (`de-editor-core/src/annotation_agent.rs`): it opens the Agent tab (a
  fresh chat tab when the current one has a conversation or a running
  turn), writes the note's text as the draft and stages `@`-mentions of the
  top-level layers around it (`surrounding_layers`: within 24 px of the
  note, else the nearest within 600 px, never another annotation, at most
  3; a note inside a frame is placed in page coordinates first). The note
  itself is staged only when it is blank, so its text reaches the model
  once. Nothing is sent until the user presses Send.
- Permission prompts: Settings ▸ General ▸ "Ask before destructive agent
  actions" (`AgentSettings::confirm_destructive_agent_actions`, off by
  default, persisted as `confirm_destructive_agent_actions`). With it on,
  every agent tool call is gated by `EditorState::gate_agent_tool_with`
  (`de-editor-core/src/agent_permission.rs`). `destructive_action` flags
  delete_node / delete_selected / cut_selected / delete_page / remove_page /
  delete_component / delete_variable / replace_node, `set_variables` with
  `replace`, `batch_design` operations with `D(...)` or `R(...)` (a `script`
  is run to its operations first, `de_host_services::agent_permission_classify`;
  one that does not expand asks; `nodes_json` only inserts), an `execute`
  script whose dry run on the request's snapshot
  (`de_mcp::script_execute::execute_effects`, nothing applied, rendered or
  written) deletes, replaces, exports or overwrites the variables, or that
  cannot be judged (a throw, a failed write, the time limit), and file
  writes: the saves (`save_document`, `save_theme_preset`), any
  `outputPath` / `outputDir`, and a `filePath` on a tool that is not
  read-only (it rewrites that `.de`); inline exports write nothing and do
  not ask. Callers: the chat and design-agent loops and their sub-agents in
  the desktop's `execute_tool_requests`, and agents on the live MCP server
  (CLI / ACP) in `mcp_live/permission.rs`. A prompt belongs to one call id
  on one chat tab, so an answer never approves another, identical call; an
  MCP prompt opens on the tab on screen and stays there. MCP call ids start
  at `EXTERNAL_CALL_IDS`: those prompts are not the chat's, so Stop, a new
  send and New chat leave them alone. An answered chat prompt whose call is
  gone does not block its tab. The desktop holds a
  flagged call (`ChatSession::defer_tool_request`) until the user answers
  in the band above the input (`ai_chat_permission_prompt.rs`, the MCP
  notice's slot; Allow / Deny sized through `LabelWidths`; the sentence is
  made once with the prompt and the labels are the catalog's strings, so a
  frame allocates nothing); Allow runs it, Deny answers `DECLINED_RESULT`.
  `ChatToolRequest::hold` settles the worker's 60 s timeout against the
  host: whichever moves first wins (compare-and-swap), so a held call waits
  however long and a call its worker gave up on is never run. Stop, New
  chat (also the "+" tab's) and a new send end the turn: its prompt is
  dropped from the run's tab (`ChatState::drop_turn_permission`, also when
  Stop comes from another tab, as closing the document does) and its held
  call reads as declined; a closed tab and quit do the same. The MCP
  connection reads the setting from `LiveShared` (published at server
  start by `McpLiveServer::note_editor` and on every pump; nothing is
  classified or asked with it off), never asks while holding the state
  lock, and waits at most 50 s (`PERMISSION_DEADLINE`). A live `execute`
  (no `filePath`, or `live://canvas`) is asked about once, from its dry
  run: under the lock on a snapshot, which is let go before the question;
  the real run retakes the lock on a fresh snapshot inside
  `de_mcp::script_execute::pinned`, on the dry run's `ExecuteClock`
  (`Math.random` seeded and `Date` frozen from it in every run, so both
  take the same branches), and fails, applying nothing, when it would make
  a destructive call the dry run did not (the document changed while the
  prompt was open). An `execute` on another file asks before the lock like
  any other call. Past the deadline the connection
  refuses the call, the pump closes the prompt, and a late Allow
  runs nothing. Replacing or opening the document and quitting decline
  every open prompt (`decline_all_agent_permissions`); switching the
  setting off lets each waiting call run and closes its prompt. A prompt
  opened on a tab that is not on screen, or with the chat minimized, raises
  `chat.permission.waiting`; only a new prompt repaints.
