#!/usr/bin/env bash
# tools/check-text-measure.sh — chrome text must be measured in the family
# it is painted in.
#
# Two ways a widget gets this wrong, both silent:
#
# 1. It measures FAMILY-BLIND. `RenderBackend::measure_text` (and its
#    `_weighted` / `_styled` siblings) resolve the backend's default typeface
#    — the bundled Roboto on native — while every chrome string is DRAWN as a
#    named run. The chrome face is wider than Roboto at the same point size,
#    so the blind call under-reports the painted width.
#
# 2. It measures in ONE NAMED FAMILY and paints in ANOTHER (#441): a label
#    fitted / centred in Manrope (`text_metrics::CHROME_FONT_FAMILY`) but
#    drawn as a literal `"system-ui"` run (SF Pro on macOS). Both calls are
#    family-aware, so rule 1 cannot see it.
#
# Nothing errors when either happens. An ellipsizer believes a string fits
# and emits no `…`, so the content clip shears the last glyph in half; a
# centred label lands off centre; a tooltip bubble sized as
# `measured + padding` is born too narrow for its own text; a caret drifts
# off the glyph being edited. None of it reproduces in CI by eye, which is
# what makes this worth a build gate.
#
# The sanctioned path is `crate::widgets::text_metrics` (`measure_chrome` /
# `fit_chrome` / `centered_text_x` / `measure_in_family`) or
# `label_widths::LabelWidths`, with the family named by a constant that the
# paint call names too. The tests in `widgets/chrome_family_paint_tests/`
# check that paint and measurement agree per surface; this gate keeps the
# literals that let them drift apart out of widget code.
#
# Rules (widget code = crates/de-editor-ui/src/widgets):
#   R1  no family-blind measurement: `.measure_text(`, `.measure_text_weighted(`,
#       `.measure_text_styled(` (also called as `RenderBackend::measure_text(..)`),
#       and no family-aware measurement handed the empty family `""`, which
#       resolves the same default face.
#   R2  no `"system-ui"` literal in code (comments may name it):
#       chrome paints in CHROME_FONT_FAMILY.
#   R3  no string-literal font family in a paint run (`TextLayout::single_run`)
#       or a family-aware measurement (`measure_text_family[_styled]`,
#       `measure_in_family[_weighted]`, `fit_in_family`, `LabelWidths::styled`
#       / `wrap` / `fit` / `unkept`): a family is a named constant, so the run and its
#       measurement can be seen to name the same one. A paint run may name
#       `""` (the backend's default face: canvas mock-widget labels, measured
#       blind under R1's allowlist).
#   R4  no width estimated per character: a per-character advance constant
#       (`CHAR_W`, `*_CHAR_WIDTH`, `CHAR_UNIT_PX`, `ADVANCE_EM`,
#       `TEXT_WIDTH_FACTOR`, …), a character count times a number, a byte
#       length times a literal number, an `is_ascii()` or code-point split
#       between widths (em fractions or pixels), or a box width divided by
#       `font_size * 0.x`. A label-sized box reads `LabelWidths` (measuring at
#       paint, cached at hit-test). True monospace grids and test code are
#       allowed, see R4_ALLOWED.
#
# Exit semantics:
#   0   PASS — no violation in widget code.
#   1   FAIL — a rule above was broken; each hit is listed.

set -euo pipefail

WIDGETS="crates/de-editor-ui/src/widgets"
status=0

report() {
  local title="$1" hits="$2" help="$3"
  printf 'FAIL: %s\n\n%s\n\n%b\n\n' "${title}" "${hits}" "${help}" >&2
  status=1
}

# ---------------------------------------------------------------------
# Call scan shared by R1 (empty family) and R3 (literal family).
#
# Test modules build fixtures with ad-hoc family names ("Wide Sans",
# "Arial", …) to model a font gap; they are not chrome. Test files are
# skipped by name; the one inline `#[cfg(test)]` fixture that does it in a
# non-test file is listed.
#   canvas_text_edit.rs — its tests module measures a made-up "Wide Sans".
R3_SKIP_FILE='(_tests\.rs|/[a-z_]*_tests/[^/]*\.rs|/test_[a-z_]*\.rs|/canvas_text_edit\.rs)$'

r3_files=()
while IFS= read -r file; do
  if ! printf '%s\n' "${file}" | grep -qE "${R3_SKIP_FILE}"; then
    r3_files+=("${file}")
  fi
done < <(find "${WIDGETS}" -name '*.rs' | sort)

# For each call, split its top-level arguments (strings and nested brackets
# respected) and look at the family argument: a non-empty string literal is
# an R3 hit (`LITERAL<TAB>…`), the empty literal in a measurement is an R1
# hit (`BLIND<TAB>…`). `name => [arg index, required arg count or 0 for any]`.
scan_hits="$(perl -0777 -ne '
  my %family_arg = (
    "single_run"                 => [1, 0],
    "measure_text_family"        => [2, 0],
    "measure_text_family_styled" => [2, 0],
    "measure_in_family"          => [3, 0],
    "measure_in_family_weighted" => [3, 0],
    "fit_in_family"              => [4, 0],
    "styled"                     => [2, 4],
    "wrap"                       => [3, 5],
    "fit"                        => [3, 5],
    "unkept"                     => [2, 4],
  );
  my $src = $_;
  while ($src =~ /(?<!fn )\b(single_run|measure_text_family_styled|measure_text_family|measure_in_family_weighted|measure_in_family|fit_in_family|styled|wrap|fit|unkept)\s*\(/g) {
    my ($name, $start) = ($1, pos($src));
    my ($depth, $i, $cur) = (1, $start, "");
    my @args;
    while ($i < length($src) && $depth > 0) {
      my $c = substr($src, $i, 1);
      if ($c eq "\"") {
        my $j = $i + 1;
        while ($j < length($src)) {
          my $d = substr($src, $j, 1);
          if ($d eq "\\") { $j += 2; next; }
          last if $d eq "\"";
          $j++;
        }
        $cur .= substr($src, $i, $j - $i + 1);
        $i = $j + 1;
        next;
      }
      if ($c =~ /[\(\[\{]/) { $depth++; }
      elsif ($c =~ /[\)\]\}]/) { $depth--; last if $depth == 0; }
      elsif ($c eq "," && $depth == 1) { push @args, $cur; $cur = ""; $i++; next; }
      $cur .= $c;
      $i++;
    }
    push @args, $cur if $cur =~ /\S/;
    my ($index, $count) = @{ $family_arg{$name} };
    next if $count && scalar(@args) != $count;
    next if $index >= scalar(@args);
    my $arg = $args[$index];
    $arg =~ s/^\s+|\s+$//g;
    next unless $arg =~ /^"(.*)"$/s;
    my $family = $1;
    my $line = 1 + (substr($src, 0, $start) =~ tr/\n//);
    if ($family ne "") {
      print "LITERAL\t$ARGV:$line: $name(.., \"$family\", ..)\n";
    } elsif ($name ne "single_run") {
      print "BLIND\t$ARGV:$line: $name(.., \"\", ..)\n";
    }
  }
' "${r3_files[@]}" || true)"

r3_hits="$(printf '%s\n' "${scan_hits}" | sed -n 's/^LITERAL\t//p')"

# ---------------------------------------------------------------------
# R1 — family-blind measurement.
#
# Files that legitimately name the blind calls:
#   text_metrics.rs          — defines the sanctioned wrappers; its tests
#                              compare blind against family-aware.
#   text_input_backend.rs    — a decorating `RenderBackend` that must forward
#                              every trait method, blind ones included.
#   test_family_gap_backend.rs / test_capture_backend.rs
#                            — test backends implementing the trait.
#   text_metrics_paint_tests.rs
#                            — the cross-panel guard's negative control
#                              paints a deliberately blind fitter.
#   canvas_viewport_widget.rs
#                            — canvas mock-widget tab labels: document
#                              content painted in the default face (`""`),
#                              so the default-face measurement IS the
#                              painted family.
R1_ALLOWED='^crates/de-editor-ui/src/widgets/(text_metrics|text_metrics_paint_tests|text_input_backend|test_family_gap_backend|test_capture_backend|canvas_viewport_widget)\.rs:'

r1_hits="$( { grep -RInE '(\.|::)[[:space:]]*measure_text(_weighted|_styled)?[[:space:]]*\(' "${WIDGETS}" 2>/dev/null \
    || true; printf '%s\n' "${scan_hits}" | sed -n 's/^BLIND\t//p'; } \
  | grep -vE "${R1_ALLOWED}" \
  | grep -v '^$' \
  || true)"

if [ -n "${r1_hits}" ]; then
  report "family-blind text measurement in widget code" "${r1_hits}" \
'RenderBackend::measure_text[_weighted|_styled] resolves the backend default
font, not the family these runs are painted with, and so does a family-aware
call handed the empty family "". Measure through
crate::widgets::text_metrics instead:

  cx.backend.measure_text(s, size)
    -> text_metrics::measure_chrome(cx.backend, s, size)
  cx.backend.measure_text_weighted(s, size, weight)
    -> text_metrics::measure_chrome_weighted(cx.backend, s, size, weight)
  ellipsize_to_width(s, w, |t| cx.backend.measure_text(t, size))
    -> text_metrics::fit_chrome(cx.backend, s, w, size)
  rect.origin.x + (rect.size.x - measured) / 2.0
    -> text_metrics::centered_text_x(cx.backend, s, size, rect)

For a run drawn in some other family (a jian component painting in
"Inter", a monospace readout), name that family:
  text_metrics::measure_in_family / fit_in_family.'
fi

# ---------------------------------------------------------------------
# R2 — the "system-ui" literal. Comment lines (`//`, `///`, `//!`) may name
# it when they explain the rule.
#
#   chrome_family_paint_tests/mod.rs
#     — the negative controls paint a deliberately mismatched
#       "system-ui" run to prove the paint/measure check can fail.
R2_ALLOWED='^crates/de-editor-ui/src/widgets/chrome_family_paint_tests/mod\.rs:'

r2_hits="$(grep -RIn '"system-ui"' "${WIDGETS}" 2>/dev/null \
  | grep -vE "${R2_ALLOWED}" \
  | grep -vE '^[^:]+:[0-9]+:[[:space:]]*//' \
  || true)"

if [ -n "${r2_hits}" ]; then
  report 'chrome painted or measured in a literal "system-ui"' "${r2_hits}" \
'The chrome font is Manrope (text_metrics::CHROME_FONT_FAMILY), and every
chrome measurer (measure_chrome, fit_chrome, centered_text_x, LabelWidths)
measures in it. A run drawn as "system-ui" paints SF Pro on macOS, so it is
fitted, centred and hit-tested against a face it is not drawn in (#441).

  TextLayout::single_run(text, "system-ui", ...)
    -> TextLayout::single_run(text, text_metrics::CHROME_FONT_FAMILY, ...)

A run that is deliberately not chrome (document text) names its own
constant, e.g. de_editor_core::text_defaults::FONT_FAMILY.'
fi

if [ -n "${r3_hits}" ]; then
  report "string-literal font family in a widget paint run or measurement" "${r3_hits}" \
'Name the family through a constant that the paint run and its measurement
both use, so they cannot drift apart:

  chrome                    text_metrics::CHROME_FONT_FAMILY
  hex / code readouts       text_metrics::MONO_FONT_FAMILY
  a jian component s face   a local const naming it, with a comment
                            (e.g. SELECT_TRIGGER_FAMILY in text_metrics.rs)'
fi

# ---------------------------------------------------------------------
# R4 — widths estimated per character (#476).
#
# Scans the files R3 does, less `tests.rs` / `tests/` and each file's trailing
# `#[cfg(test)] mod … {` block (clippy keeps test modules last) and comment
# lines. Whitespace in a pattern may span lines, as rustfmt breaks chains.
r4_files=()
for file in "${r3_files[@]}"; do
  case "${file}" in
    */tests.rs | */tests/*) ;;
    *) r4_files+=("${file}") ;;
  esac
done

r4_hits="$(perl -0777 -ne '
  my $src = $_;
  $src =~ s/^#\[cfg\(test\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{.*//ms;
  $src =~ s{^([ \t]*)//[^\n]*}{$1}mg;
  my $em = qr/0?\.\d+/;
  my $value = qr/[\w.:]+/;
  # A width a branch yields: an em fraction of a size, or literal pixels.
  my $width = qr/(?:$value\s*\*\s*$em|$em\s*\*\s*$value|\d+\.\d+)/;
  # A field or constant named after a font or its size ("rect.size.x" is not).
  my $size = qr/(?:\w+(?:\.|::))*\w*(?i:font|size)\w*/;
  my %seen;
  for my $pattern (
    qr/\bconst\s+\w*(?:CHAR_?W|CHAR_?WIDTH|CHAR_?ADV|CHAR_?ADVANCE|(?:CHAR|GLYPH|UNIT)\w*_PX|CHAR_?UNITS?|(?:CHAR|GLYPH|TEXT)_?EM|ADVANCE_?(?:EM|PX)|GLYPH_?(?:W|WIDTH|ADVANCE)|WIDTH_FACTOR|WIDTH_RATIO)\s*:\s*f32[^;]*;/,
    qr/[\w.()]*\.chars\(\)\s*\.count\(\)\s*as\s+f32\s*\)?\s*\*\s*$value(?:\s*\*\s*$value)?/,
    qr/$value\s*\*\s*\(?\s*$value\.chars\(\)\s*\.count\(\)\s*as\s+f32/,
    qr/[\w.()]*\.len\(\)\s*as\s+f32\s*\)?\s*\*\s*\d+(?:\.\d+)?/,
    qr/\b\d+(?:\.\d+)?\s*\*\s*\(?\s*$value\.len\(\)\s*as\s+f32/,
    qr/is_ascii\w*\(\)[^;{}]*\{\s*$width\s*\}(?:\s*else\s*\{[^{}]*\})?/,
    qr/is_ascii\w*\(\)\s*=>\s*$width/,
    qr/(?:as\s+u32\s*\)?\s*[<>]=?\s*(?:0x[0-9A-Fa-f_]+|\d+)|[<>]=?\s*\x27\\u\{[0-9A-Fa-f]+\}\x27)[^;{}]*(?:\{|=>)\s*$width/,
    qr{/\s*\(\s*(?:$size\s*\*\s*$em|$em\s*\*\s*$size)\s*\)},
  ) {
    while ($src =~ /$pattern/g) {
      my ($start, $text) = ($-[0], $&);
      my $line = 1 + (substr($src, 0, $start) =~ tr/\n//);
      $text =~ s/\s+/ /g;
      print "$ARGV:$line: $text\n" unless $seen{$line}++;
    }
  }
' "${r4_files[@]}" || true)"

# Each entry names the file and the whole estimate, and excuses ONE hit, so a
# second estimate in an allowed file is rejected even when it reads the same.
R4_ALLOWED=(
  # True monospace: every glyph of the face has the same advance, so a
  # column count times that advance is the width, not an estimate.
  'shader_source_editor\.rs:[0-9]+: const CHAR_W: f32 = CODE_FONT_SIZE \* 0\.6;'
  'property_panel_code_complete\.rs:[0-9]+: const CODE_CHAR_W: f32 = CODE_FONT_SIZE \* 0\.55;'
  'agent_settings_mcp\.rs:[0-9]+: endpoint\.chars\(\)\.count\(\) as f32 \* ENDPOINT_FONT \* 0\.6'
  'agent_settings_mcp\.rs:[0-9]+: / \(SNIPPET_FONT \* 0\.6\)'
  'agent_settings_install_command\.rs:[0-9]+: const ADVANCE_EM: f32 = 0\.6;'
  'home_surface_mcp_popover\.rs:[0-9]+: / \(size \* 0\.6\)'
  # The Git diff scrolls and tints by column. Its lines are painted in the
  # chrome face, so its column is only nominal; no hit box is sized by it.
  'git_panel_diff\.rs:[0-9]+: const CHAR_W: f32 = 6\.0;'
  # The one sanctioned estimate: what a run nothing has measured yet reads.
  'label_widths\.rs:[0-9]+: is_ascii_uppercase\(\) \|\| c\.is_ascii_digit\(\) \{ size \* 0\.64 \}'
  'label_widths\.rs:[0-9]+: is_ascii\(\) \{ size \* 0\.54 \}'
  # A list height: rows times the row pitch.
  'tree\.rs:[0-9]+: self\.items\.len\(\) as f32 \* 28\.0'
  # Estimates older than this rule, still to be moved to LabelWidths. Do
  # not add to this group.
  'property_panel_code_framework\.rs:[0-9]+: is_ascii\(\) \{ CHIP_FONT_SIZE \* 0\.55 \} else \{ CHIP_FONT_SIZE \}'
  'property_panel_code_chips\.rs:[0-9]+: s\.chars\(\)\.count\(\) as f32 \* CHIP_FONT \* 0\.6'
  'ai_chat_transcript_tools\.rs:[0-9]+: \(source\.chars\(\)\.count\(\) as f32 \* 5\.5'
  # Drives the chat's wrapping and selection offsets, not only a box.
  'ai_chat_transcript\.rs:[0-9]+: const CHAR_UNIT_PX: f32 = 6\.3;'
  'variables_panel/geometry\.rs:[0-9]+: is_ascii\(\) \{ size \* 0\.55 \} else \{ size \}'
  'layer_panel_metrics\.rs:[0-9]+: const TEXT_WIDTH_FACTOR: f32 = 0\.56;'
  'layer_panel_paint\.rs:[0-9]+: s\.chars\(\)\.count\(\) as f32 \* font_size \* TEXT_WIDTH_FACTOR'
)
for allowed in "${R4_ALLOWED[@]}"; do
  excused="$(printf '%s\n' "${r4_hits}" | grep -nE "/${allowed}$" | head -n 1 | cut -d: -f1 || true)"
  if [ -n "${excused}" ]; then
    r4_hits="$(printf '%s\n' "${r4_hits}" | sed "${excused}d")"
  fi
done

if [ -n "${r4_hits}" ]; then
  report "width estimated per character in widget code" "${r4_hits}" \
'A box sized from a character count is not the box its label needs: Manrope
is proportional, CJK and Thai advance differently, and the hit area drifts
from what is painted. Write the layout once against
crate::widgets::label_widths::LabelWidths:

  paint     LabelWidths::measuring(cx.backend)
  hit-test  LabelWidths::cached()
  a label too wide for its box   LabelWidths::fit / fit_chrome

A monospace grid (code, an endpoint URL) may keep its column width: add it
to R4_ALLOWED with the reason.'
fi

if [ "${status}" -ne 0 ]; then
  exit "${status}"
fi

echo "PASS: text measurement check"
