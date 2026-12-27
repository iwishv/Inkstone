use gpui::{
    App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId,
    Pixels, StyledText, Window, px,
};

/// Keep full layout and hit testing, but don't paint a partial line above the status bar.
pub(crate) struct WholeLines(pub(crate) StyledText);

impl IntoElement for WholeLines {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for WholeLines {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.0.request_layout(id, inspector, w, cx)
    }
    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        self.0.prepaint(id, inspector, bounds, state, w, cx)
    }
    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        pre: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        let mut mask = w.content_mask();
        let bottom = mask.bounds.bottom();
        let line = self.0.layout().line_height();
        let clip = if bounds.bottom() > bottom
            && bounds.top() < bottom
            && line > px(0.)
            && mask.bounds.size.height >= line * 2.
        {
            let edge = px(clip_bottom(bounds.top().into(), bottom.into(), line.into()));
            mask.bounds.size.height = edge - mask.bounds.top();
            Some(mask)
        } else {
            None
        };
        w.with_content_mask(clip, |w| {
            self.0.paint(id, inspector, bounds, state, pre, w, cx)
        });
    }
}

fn clip_bottom(top: f32, bottom: f32, line: f32) -> f32 {
    top + ((bottom - top) / line).floor() * line
}

#[cfg(test)]
mod tests {
    use super::clip_bottom;
    #[test]
    fn wrapped_paragraph_at_status_bar() {
        // A 30px line starting at 116px crosses the status bar at 133px.
        assert_eq!(clip_bottom(56., 133., 30.), 116.);
        assert_eq!(clip_bottom(56., 146., 30.), 146.);
        assert_eq!(clip_bottom(-34., 133., 30.), 116.);
    }
}
