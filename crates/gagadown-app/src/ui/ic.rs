//! Embedded UI artwork. GPUI caches the masks by asset name and pixel size.
use super::*;

#[derive(Clone, Copy)]
pub(crate) struct Icon {
    name: &'static str,
    scale: f32,
    bytes: &'static [u8],
}

macro_rules! asset {
    ($name:literal) => {
        asset!($name, 1.)
    };
    ($name:literal, $scale:literal) => {
        Icon {
            scale: $scale,
            name: $name,
            bytes: include_bytes!(concat!("../../../../assets/icons/", $name, ".svg")),
        }
    };
}

// Match the visible extent (about 12–13 px per 16 px slot) across
// differently padded view boxes without changing hit targets or alignment.
// Jiggicons 0.1.3, free outline variant.
pub(crate) const DOWNLOAD_SIMPLE: Icon = asset!("jiggicons/download");
pub(crate) const FOLDER_OPEN: Icon = asset!("jiggicons/folder");
pub(crate) const PUZZLE_PIECE: Icon = asset!("jiggicons/puzzle-piece");
pub(crate) const FILE_AUDIO: Icon = asset!("jiggicons/music-note-2");
pub(crate) const FILE_IMAGE: Icon = asset!("jiggicons/camera");
pub(crate) const APP_WINDOW: Icon = asset!("jiggicons/laptop");
pub(crate) const HARD_DRIVES: Icon = asset!("jiggicons/cube");
pub(crate) const FILE_PDF: Icon = asset!("jiggicons/book");
pub(crate) const FILE_TEXT: Icon = asset!("jiggicons/receipt");
pub(crate) const FILE_X: Icon = asset!("jiggicons/eraser");
pub(crate) const GLOBE: Icon = asset!("jiggicons/globe");

// Wonder Icons 1.0.2, using the drawing closest to the control size.
pub(crate) const ARROW_SQUARE_OUT: Icon = asset!("wonder/external-link-16", 1.25);
pub(crate) const COPY: Icon = asset!("wonder/copy-16", 1.25);
pub(crate) const ARROWS_HORIZONTAL: Icon = asset!("wonder/arrow-left-arrow-right-16");
pub(crate) const ARROW_CLOCKWISE: Icon = asset!("wonder/refresh-16");
pub(crate) const ARROW_DOWN: Icon = asset!("wonder/arrow-down-16", 1.125);
pub(crate) const CARET_DOWN: Icon = asset!("wonder/chevron-down-16");
pub(crate) const CARET_RIGHT: Icon = asset!("wonder/chevron-right-16");
pub(crate) const DISC: Icon = asset!("wonder/target-24");
pub(crate) const FILE: Icon = asset!("wonder/file-24");
pub(crate) const FILE_CODE: Icon = asset!("wonder/curly-brackets-24");
pub(crate) const FILE_VIDEO: Icon = asset!("wonder/app-window-play-24");
pub(crate) const FILE_ZIP: Icon = asset!("wonder/archive-24");
pub(crate) const GEAR_SIX: Icon = asset!("wonder/settings-20", 1.09);
pub(crate) const INFO: Icon = asset!("wonder/info-circle-16");
pub(crate) const LINK: Icon = asset!("wonder/link-16", 1.25);
pub(crate) const MINUS: Icon = asset!("wonder/minus-16");
pub(crate) const PAUSE: Icon = asset!("wonder/pause-16", 1.125);
pub(crate) const PLAY: Icon = asset!("wonder/play-16", 1.125);
pub(crate) const SQUARE: Icon = asset!("wonder/square-16");
pub(crate) const TRASH: Icon = asset!("wonder/trash-16", 1.125);
pub(crate) const X: Icon = asset!("wonder/close-16", 1.25);
pub(crate) const SUCCESS: Icon = asset!("wonder/circle-check-filled-16", 1.125);
pub(crate) const WARNING: Icon = asset!("wonder/warning-filled-16", 1.125);
pub(crate) const CHECK: Icon = asset!("wonder/check-16");
pub(crate) const TRASH_NAV: Icon = asset!("wonder/trash-20", 1.18);

// Read the inherited tint at paint time, including hover, danger and disabled states.
pub(crate) fn icon(glyph: Icon, sz: f32) -> Div {
    div().size(px(sz)).flex_shrink_0().child(
        gpui::canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let color = window.text_style().color;
                if let Err(err) = window.paint_svg(
                    bounds.dilate(px(((glyph.scale - 1.) * sz * 0.5).round())),
                    glyph.name.into(),
                    Some(glyph.bytes),
                    Default::default(),
                    color,
                    cx,
                ) {
                    tracing::warn!("Icon {}: {err}", glyph.name);
                }
            },
        )
        .size_full(),
    )
}

pub(super) fn caret(angle: f32, color: u32) -> impl IntoElement {
    gpui::svg()
        .data(CARET_DOWN.bytes)
        .size(px(16.))
        .flex_shrink_0()
        .text_color(rgb(color))
        .with_transformation(gpui::Transformation::rotate(gpui::radians(angle)))
}

// Keep a single, fixed-size hit target. Only the cached SVG layers move.
pub(super) fn feedback(folder: bool, p: Pal, t: f32) -> Div {
    let motion = 1. - (1. - t * 2.).abs();
    let base = if folder { FOLDER_OPEN } else { COPY };
    let mut slot = row()
        .relative()
        .size(px(20.))
        .flex_shrink_0()
        .justify_center();
    if folder {
        let tint = anim::blend_rgb(p.accent, p.weak, t);
        slot = slot.child(
            icon(base, 18.)
                .relative()
                .top(px(-2. * t))
                .opacity(1. - 0.18 * motion)
                .text_color(rgb(tint)),
        );
        if t > 0. {
            // An opening front flap pivots around the bottom of the folder.
            slot = slot.child(div().absolute().left(px(3.)).top(px(9. - t))
                .w(px(14.)).h(px(7.)).opacity(t)
                .child(gpui::svg().data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 14 7"><path d="M0 6 1.5 1Q1.8 0 3 0H13Q14 0 13.8 1L12.5 5.8Q12 7 11 7H1Q0 7 0 6Z"/></svg>"#)
                    .size_full().text_color(rgb(tint))
                    .with_transformation(gpui::Transformation::scale(size(1., 0.75 + 0.25 * t)))));
        }
    } else {
        if t < 1. {
            slot = slot.child(
                icon(base, 18.)
                    .relative()
                    .top(px(-2. * t))
                    .text_color(rgb(p.weak))
                    .opacity(1. - t),
            );
        }
        if t > 0. {
            slot = slot.child(
                div().absolute().inset_0().opacity(t).child(
                    gpui::svg()
                        .data(SUCCESS.bytes)
                        .size_full()
                        .text_color(rgb(p.green))
                        .with_transformation(gpui::Transformation::scale(size(
                            1. - motion * 0.12,
                            1. - motion * 0.12,
                        ))),
                ),
            );
        }
    }
    slot
}
