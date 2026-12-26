use super::ai_chat_transcript::{
    body_font, draw_line, line_h, ActionStep, Collapsible, ACTION_DETAIL_GAP, ACTION_DETAIL_LINE_H,
    HEADER_H,
};
use super::ai_chat_transcript_activity::{
    paint_activity_chrome, TranscriptActivityChrome, TranscriptActivityStatus, LABEL_X,
};
use crate::theme::Theme;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::PaintCx;
use crate::{Point2D, Rect};

const RETRY_ICON_SIZE: f32 = 14.0;
/// The disclosure chevron and the gap before it.
const EXPANDER_RESERVE: f32 = 20.0;
/// The retry glyph and the gap before it.
const RETRY_RESERVE: f32 = 22.0;

fn right_reserve(step: &ActionStep) -> f32 {
    (if step.details.is_empty() {
        0.0
    } else {
        EXPANDER_RESERVE
    }) + if step.retryable { RETRY_RESERVE } else { 0.0 }
}

/// The retry icon's paint/hit rect for a retryable failed row — `None` when
/// the row has nothing to retry (see `ActionStep::retryable`). Exposed
/// `pub(crate)` so the transcript hit-test uses the SAME rect the paint
/// below draws, instead of a second hand-derived copy that could drift.
pub(crate) fn retry_icon_rect(step: &ActionStep) -> Option<Rect> {
    if !step.retryable {
        return None;
    }
    let expander = if step.details.is_empty() {
        0.0
    } else {
        EXPANDER_RESERVE
    };
    let x = step.rect.origin.x + step.rect.size.x - expander - RETRY_RESERVE;
    let y = step.header.origin.y + (step.header.size.y - RETRY_ICON_SIZE) / 2.0;
    Some(Rect::xywh(x, y, RETRY_ICON_SIZE, RETRY_ICON_SIZE))
}

pub(crate) fn paint_action_step(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    step: &ActionStep,
    now_ms: u64,
) {
    let label_color = if step.failed {
        theme.destructive
    } else if step.active {
        theme.foreground
    } else {
        theme.muted_foreground
    };
    let status = if step.failed {
        TranscriptActivityStatus::Error
    } else if step.stopped {
        TranscriptActivityStatus::Stopped
    } else if step.done {
        TranscriptActivityStatus::Done
    } else if step.active {
        TranscriptActivityStatus::Running
    } else {
        TranscriptActivityStatus::Pending
    };
    paint_activity_chrome(
        cx,
        theme,
        TranscriptActivityChrome {
            header: step.header,
            label: &step.label,
            label_color,
            // Collapsed, the first detail reads inline after the label.
            detail: (!step.expanded)
                .then(|| step.details.first().map(String::as_str))
                .flatten(),
            status,
            expanded: (!step.details.is_empty()).then_some(step.expanded),
            right_reserve: right_reserve(step),
        },
        now_ms,
    );
    if let Some(retry_rect) = retry_icon_rect(step) {
        draw_icon(
            cx.backend,
            Icon::RefreshCw,
            retry_rect.origin,
            RETRY_ICON_SIZE,
            theme.muted_foreground,
            1.4,
        );
    }

    if step.expanded && !step.details.is_empty() {
        cx.backend.save();
        cx.backend.clip_rect(step.rect);
        let mut baseline = step.header.origin.y + step.header.size.y + ACTION_DETAIL_GAP + 10.0;
        for line in &step.details {
            draw_line(
                cx,
                line,
                step.rect.origin.x + LABEL_X,
                baseline,
                11.0,
                theme.muted_subtle,
            );
            baseline += ACTION_DETAIL_LINE_H;
        }
        cx.backend.restore();
    }
}

/// The thinking block (#26): a quiet "Thought for Ns" header with a
/// chevron, and when open, the reasoning in the third text tone beside a
/// hairline.
pub(crate) fn paint_collapsible(cx: &mut PaintCx<'_>, theme: &Theme, block: &Collapsible) {
    let icon = if block.collapsed {
        Icon::ChevronRight
    } else {
        Icon::ChevronDown
    };
    draw_icon(
        cx.backend,
        icon,
        Point2D::new(
            block.header.origin.x,
            block.header.origin.y + (HEADER_H - 12.0) / 2.0,
        ),
        12.0,
        theme.muted_subtle,
        1.6,
    );
    draw_line(
        cx,
        &block.label,
        block.header.origin.x + 18.0,
        block.header.origin.y + HEADER_H / 2.0 + 12.0 * 0.35,
        12.0,
        theme.muted_subtle,
    );
    if !block.collapsed && !block.lines.is_empty() {
        cx.backend.fill_rect(
            Rect::xywh(
                block.body.origin.x + 5.0,
                block.body.origin.y,
                1.0,
                block.body.size.y,
            ),
            theme.border,
        );
        cx.backend.save();
        cx.backend.clip_rect(block.body);
        let mut baseline = block.body.origin.y
            + super::ai_chat_transcript::BUBBLE_PAD
            + super::ai_chat_transcript::line_baseline();
        for line in &block.lines {
            draw_line(
                cx,
                line,
                block.body.origin.x + 18.0,
                baseline,
                body_font() - 1.0,
                theme.muted_subtle,
            );
            baseline += line_h();
        }
        cx.backend.restore();
    }
}
