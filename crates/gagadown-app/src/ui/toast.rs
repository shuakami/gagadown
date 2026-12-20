use super::*;

const ENTER: Duration = Duration::from_millis(175);
const EXIT: Duration = Duration::from_millis(140);

pub(crate) struct Toast {
    message: String,
    detail: Option<String>,
    error: bool,
    entered: Instant,
    expires: Instant,
}

fn push(
    stack: &mut Vec<Toast>,
    message: String,
    detail: Option<String>,
    error: bool,
    now: Instant,
) {
    stack.retain(|item| item.expires > now);
    let expires = now
        + Duration::from_millis(if error || message.chars().count() > 48 {
            4800
        } else {
            2400
        });
    if let Some(old) = stack
        .iter_mut()
        .find(|item| item.message == message && item.error == error && item.detail == detail)
    {
        old.expires = expires;
        return;
    }
    if stack.len() >= 3 {
        stack.remove(0);
    }
    stack.push(Toast {
        message,
        detail,
        error,
        entered: now,
        expires,
    });
}

impl Desktop {
    pub(crate) fn toast(&mut self, message: impl Into<String>, error: bool) {
        push(
            &mut self.toasts,
            message.into(),
            None,
            error,
            Instant::now(),
        );
    }

    pub(crate) fn error_toast(&mut self, title: String, reason: String) {
        push(&mut self.toasts, title, Some(reason), true, Instant::now());
    }

    pub(super) fn toasts_overlay(&mut self, p: Pal, cx: &mut Cx) -> Option<Div> {
        let now = Instant::now();
        self.toasts.retain(|toast| toast.expires > now);
        if self.toasts.is_empty() {
            self.toast_wake = None;
            return None;
        }
        let reduced = self.anim.reduced();
        // Wake once at the next departure. No frame loop while messages are still.
        let next = self
            .toasts
            .iter()
            .map(|toast| {
                if reduced {
                    toast.expires
                } else {
                    toast.expires - EXIT
                }
            })
            .filter(|at| *at > now)
            .min();
        if let Some(at) = next
            && self.toast_wake.is_none_or(|old| old > at || old <= now)
        {
            self.toast_wake = Some(at);
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(at.saturating_duration_since(Instant::now()))
                    .await;
                let _ = this.update(cx, |app, cx| {
                    if app.toast_wake == Some(at) {
                        app.toast_wake = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        }

        let mut stack = col()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(41.))
            .gap(px(7.))
            .items_center();
        for toast in self.toasts.iter().rev() {
            let age = now.duration_since(toast.entered);
            let left = toast.expires.duration_since(now);
            let (opacity, dy) = if reduced {
                (1., 0.)
            } else if age < ENTER {
                self.anim.request_frame();
                let t = age.as_secs_f32() / ENTER.as_secs_f32();
                ((t * 1.6).min(1.), 7. * (1. - anim::enter(t)))
            } else if left <= EXIT {
                self.anim.request_frame();
                let t = left.as_secs_f32() / EXIT.as_secs_f32();
                (anim::ease_in_out_cubic(t), 4. * (1. - t).powi(2))
            } else {
                (1., 0.)
            };
            let (glyph, tint) = if toast.error {
                (ic::WARNING, p.red)
            } else {
                (ic::SUCCESS, p.green)
            };
            stack = stack.child(
                row()
                    .relative()
                    .top(px(dy))
                    .opacity(opacity)
                    .max_w(px(412.))
                    .when(toast.detail.is_some(), |d| d.items_start().py(px(11.)))
                    .gap(px(7.))
                    .pl(px(11.))
                    .pr(px(14.))
                    .when(toast.detail.is_none(), |d| d.py(px(8.)))
                    .rounded(px(12.))
                    .bg(rgb(if p.dark { 0x292929 } else { 0xffffff }))
                    .border_1()
                    .border_color(rgba(if p.dark { 0xffffff0c } else { 0x00000009 }))
                    .shadow(vec![gpui::BoxShadow {
                        offset: gpui::point(px(0.), px(4.)),
                        blur_radius: px(16.),
                        spread_radius: px(-2.),
                        inset: false,
                        color: rgba(if p.dark { 0x0000002a } else { 0x10151b16 }).into(),
                    }])
                    .child(icon(glyph, 18.).text_color(rgb(tint)))
                    .child(
                        col()
                            .gap(px(3.))
                            .max_w(px(356.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .line_height(px(18.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(p.text))
                                    .when(toast.detail.is_some(), |d| d.truncate())
                                    .child(toast.message.clone()),
                            )
                            .when_some(toast.detail.as_ref(), |d, reason| {
                                d.child(
                                    p.sub(reason.clone())
                                        .text_size(px(12.5))
                                        .line_height(px(18.)),
                                )
                            }),
                    ),
            );
        }
        Some(stack)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_feedback_extends_the_visible_message_without_replaying_entry() {
        let t = Instant::now();
        let mut stack = vec![];
        push(&mut stack, "Copied".into(), None, false, t);
        let end = stack[0].expires;
        push(
            &mut stack,
            "Copied".into(),
            None,
            false,
            t + Duration::from_secs(1),
        );
        assert_eq!(stack.len(), 1);
        assert_eq!(stack[0].entered, t);
        assert!(stack[0].expires > end);
        for i in 0..4 {
            push(
                &mut stack,
                i.to_string(),
                None,
                true,
                t + Duration::from_secs(2),
            );
        }
        assert_eq!(stack.len(), 3);
        push(
            &mut stack,
            "new".into(),
            None,
            false,
            t + Duration::from_secs(9),
        );
        assert_eq!(stack.len(), 1);
    }
}
