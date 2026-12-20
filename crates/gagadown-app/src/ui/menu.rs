use super::*;

pub(super) const ROW_HEIGHT: f32 = 28.;
pub(super) const PADDING: f32 = 5.;
pub(super) const SEPARATOR: f32 = 7.;

pub(super) fn menu_motion(cx: &App) -> bool {
    if cx.reduce_motion() {
        return false;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SPI_GETMENUANIMATION, SystemParametersInfoW,
        };
        for setting in [SPI_GETCLIENTAREAANIMATION, SPI_GETMENUANIMATION] {
            let mut enabled = 0i32;
            // Both queries write one Win32 BOOL. Respect changes without restarting.
            if unsafe { SystemParametersInfoW(setting, 0, (&raw mut enabled).cast(), 0) } != 0
                && enabled == 0
            {
                return false;
            }
        }
    }
    true
}

#[derive(Clone, Copy)]
pub(crate) struct MenuStyle {
    dark: bool,
    surface: u32,
    text: u32,
    pub(super) glyph: u32,
    pub(super) hint: u32,
    hover: u32,
    pub(super) danger: u32,
}

impl MenuStyle {
    pub(crate) fn new(p: Pal) -> Self {
        let dark = p.dark;
        let (surface, text, glyph, hint, hover, danger) = if dark {
            (0x2c2c2c, 0xefefef, 0xcacaca, 0xa2a2a2, 0x3a3a3a, 0xff8580)
        } else {
            (0xffffff, 0x222222, 0x494949, 0x767676, 0xf1f1f1, 0xc23830)
        };
        Self {
            dark,
            surface,
            text,
            glyph,
            hint,
            hover,
            danger,
        }
    }

    pub(super) fn progress(opened: Option<Instant>, window: &Window) -> f32 {
        match opened {
            Some(start) if start.elapsed().as_secs_f32() < anim::MENU_SECS => {
                window.request_animation_frame();
                anim::enter(start.elapsed().as_secs_f32() / anim::MENU_SECS)
            }
            _ => 1.,
        }
    }

    pub(crate) fn panel(
        self,
        id: impl Into<ElementId>,
        width: f32,
        t: f32,
        origin: Option<gpui::Point<gpui::Pixels>>,
    ) -> Stateful<Div> {
        let Self {
            dark,
            surface,
            text,
            ..
        } = self;
        // Animate only the painted shell around the actual pointer, even after
        // edge clamping. Labels and hit targets never move or reflow.
        let background = gpui::canvas(
            |_, _, _| (),
            move |mut bounds, _, w, _| {
                let origin = origin.unwrap_or(bounds.origin);
                let shrink = (1. - t) * 0.05;
                bounds.origin.x += (origin.x - bounds.origin.x) * shrink;
                bounds.origin.y += (origin.y - bounds.origin.y) * shrink;
                bounds.size.width *= 1. - shrink;
                bounds.size.height *= 1. - shrink;
                let radius = px(10.).into();
                w.paint_drop_shadows(
                    bounds,
                    radius,
                    &[gpui::BoxShadow {
                        color: rgba(if dark { 0x00000015 } else { 0x00000012 }).into(),
                        offset: gpui::point(px(0.), px(3.)),
                        blur_radius: px(8.),
                        spread_radius: px(0.),
                        inset: false,
                    }],
                );
                let mut panel = gpui::fill(bounds, rgb(surface));
                panel.corner_radii = radius;
                w.paint_quad(panel);
            },
        )
        .absolute()
        .inset_0();
        col()
            .id(id.into())
            .occlude()
            .w(px(width))
            .relative()
            .p(px(PADDING))
            .text_color(rgb(text))
            .opacity(0.50 + 0.50 * t)
            .child(background)
            .text_size(px(13.))
            .line_height(px(18.))
    }
    pub(crate) fn divider(self) -> Div {
        div()
            .mx(px(7.))
            .my(px((SEPARATOR - 1.) / 2.))
            .h(px(1.))
            .bg(rgba(if self.dark { 0xffffff0c } else { 0x0000000a }))
    }
    pub(crate) fn item(
        self,
        id: impl Into<ElementId>,
        remove: bool,
        keyboard: Option<bool>,
    ) -> Stateful<Div> {
        let fill = if remove {
            rgba(0xeb50351a)
        } else {
            rgb(self.hover)
        };
        row()
            .id(id.into())
            .h(px(ROW_HEIGHT))
            .px(px(9.))
            .gap(px(8.))
            .rounded(px(6.))
            .cursor_pointer()
            .active(move |d| d.bg(fill).opacity(0.78))
            .when(remove, |d| d.text_color(rgb(self.danger)))
            .when(keyboard == Some(true), |d| d.bg(fill))
            .when(keyboard.is_none(), |d| d.hover(move |d| d.bg(fill)))
    }
}

#[test]
fn settings_menu_follows_window_appearance() {
    use WindowAppearance::*;
    for appearance in [Dark, VibrantDark, Light, VibrantLight] {
        let expected = matches!(appearance, Dark | VibrantDark);
        let palette = Pal::for_appearance(appearance, 0x007acc);
        let menu = MenuStyle::new(settings::palette(palette));
        assert_eq!(menu.dark, expected);
        assert_eq!(menu.surface, MenuStyle::new(palette).surface);
    }
}
