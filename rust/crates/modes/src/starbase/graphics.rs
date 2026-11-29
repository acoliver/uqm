//! A retained graphics view supplied by the running campaign.

use super::gfx::*;
use std::cell::{Ref, RefCell};
use std::rc::Rc;
use uqm_engine::graphics::{context::ContextLease, drawable::ContextFrame, font::FontLease};
use uqm_engine::strings::owned_table::LoadedTextTable;
use uqm_engine::Kernel;

/// The starbase drawing view. Its C-shaped callers address one of its
/// contexts at a time, so the view keeps the context they set.
pub struct Graphics {
    renderer: uqm_engine::graphics::renderer::Renderer,
    dimensions: (i32, i32),
    input: uqm_engine::input::InputSession,
    contexts: [Option<ContextLease>; 3],
    fonts: [Option<FontLease>; 3],
    off_screen: Option<ContextLease>,
    play: ContextFrame,
    gradient: ContextFrame,
    text: LoadedTextTable,
    highlight: Rc<uqm_engine::kernel::SisHighlight>,
    pc_menu: bool,
    saved_fonts: RefCell<Vec<(usize, Option<FontLease>)>>,
    saved_effects: RefCell<Vec<(usize, ContextFrame)>>,
    saved_contexts: RefCell<Vec<ContextLease>>,
    current: RefCell<Option<ContextLease>>,
}
impl Graphics {
    /// A view that draws through `current` until its callers set another
    /// context.
    pub fn new(kernel: &Kernel, dimensions: (i32, i32), current: &ContextLease) -> Self {
        let fonts = [kernel.star_con_font, kernel.tiny_font, kernel.micro_font];
        Self {
            renderer: kernel.renderer.clone(),
            dimensions,
            input: kernel.input_runtime().input().clone(),
            saved_fonts: Default::default(),
            saved_effects: Default::default(),
            saved_contexts: Default::default(),
            current: RefCell::new(Some(current.clone())),
            contexts: [
                kernel.screen_context,
                kernel.status_context,
                kernel.space_context,
            ]
            .map(|context| context.map(|value| ContextLease::retain(&kernel.renderer, value))),
            fonts: fonts.map(|font| font.map(|value| FontLease::retain(&kernel.renderer, value))),
            off_screen: kernel
                .off_screen_context
                .map(|value| ContextLease::retain(&kernel.renderer, value)),
            play: ContextFrame::retain(&kernel.renderer, kernel.play_frame),
            gradient: ContextFrame::retain(&kernel.renderer, kernel.font_grad_frame),
            text: kernel.game_text_table(),
            highlight: kernel.sis_highlight.clone(),
            pc_menu: kernel.configuration.preferences().menu == 2,
        }
    }
    pub fn off_screen_context(&self) -> &ContextLease {
        self.off_screen
            .as_ref()
            .unwrap_or_else(|| panic!("off-screen graphics context is absent"))
    }
    fn context(&self, id: ContextId) -> &ContextLease {
        self.contexts[match id {
            ContextId::Screen => 0,
            ContextId::Status => 1,
            ContextId::Space => 2,
        }]
        .as_ref()
        .unwrap_or_else(|| panic!("menu context is absent"))
    }
    /// The context the view draws through; panics when its callers cleared it.
    fn current(&self) -> Ref<'_, ContextLease> {
        Ref::map(self.current.borrow(), |current| {
            current
                .as_ref()
                .unwrap_or_else(|| panic!("no starbase context set"))
        })
    }
    fn font(&self) -> FontLease {
        self.current()
            .font_lease()
            .unwrap_or_else(|| panic!("starbase context has no font"))
    }
}
fn color(c: Rgba) -> uqm_engine::graphics::geometry::Color {
    uqm_engine::graphics::geometry::Color {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}
fn rgba(c: uqm_engine::graphics::geometry::Color) -> Rgba {
    Rgba {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}
fn point(p: Point) -> uqm_engine::graphics::geometry::Point {
    uqm_engine::graphics::geometry::Point { x: p.x, y: p.y }
}
fn rect(r: Rect) -> uqm_engine::graphics::geometry::Rect {
    uqm_engine::graphics::geometry::Rect {
        corner: point(r.corner),
        extent: uqm_engine::graphics::geometry::Extent {
            width: r.width,
            height: r.height,
        },
    }
}
fn rectangle(r: uqm_engine::graphics::geometry::Rect) -> Rect {
    Rect {
        corner: Point {
            x: r.corner.x,
            y: r.corner.y,
        },
        width: r.extent.width,
        height: r.extent.height,
    }
}
impl Gfx for Graphics {
    fn screen_size(&self) -> (i32, i32) {
        self.dimensions
    }
    fn set_context(&self, id: ContextId) -> ContextHandle {
        let previous = self.current.replace(Some(self.context(id).clone()));
        let handle = previous
            .as_ref()
            .map_or(0, |context| context.context().bits());
        self.saved_contexts.borrow_mut().extend(previous);
        ContextHandle(handle)
    }
    fn restore_context(&self, old: ContextHandle) {
        let restored = (old.0 != 0).then(|| {
            let mut saved = self.saved_contexts.borrow_mut();
            let index = saved
                .iter()
                .rposition(|context| context.context().bits() == old.0)
                .unwrap_or_else(|| panic!("menu context handle was not saved"));
            saved.remove(index)
        });
        self.current.replace(restored);
    }
    fn context_clip_rect(&self) -> Rect {
        rectangle(self.current().clip_rect())
    }
    fn set_fg_color(&self, c: Rgba) -> Rgba {
        rgba(self.current().replace_foreground(color(c)))
    }
    fn set_bg_color(&self, c: Rgba) -> Rgba {
        rgba(self.current().background(color(c)))
    }
    fn set_font(&self, id: FontId) -> FontHandle {
        let current = self.current();
        let previous = current.font_lease();
        let old = previous.as_ref().map_or(0, |font| font.font().bits());
        current.replace_font(
            self.fonts[match id {
                FontId::StarCon => 0,
                FontId::Tiny => 1,
                FontId::Micro => 2,
            }]
            .clone(),
        );
        self.saved_fonts.borrow_mut().push((old, previous));
        FontHandle(old)
    }
    fn restore_font(&self, old: FontHandle) {
        let mut saved = self.saved_fonts.borrow_mut();
        let index = saved
            .iter()
            .rposition(|(handle, _)| *handle == old.0)
            .unwrap_or_else(|| panic!("menu font handle was not saved"));
        self.current().replace_font(saved.remove(index).1);
    }
    fn set_font_effect(&self, index: Option<u16>) -> FontEffectHandle {
        let current = self.current();
        let previous = current.font_effect();
        let effect = index.map_or_else(ContextFrame::default, |i| self.gradient.wrapped_frame(i));
        let old = previous.frame().bits();
        current.set_font_effect(effect);
        self.saved_effects.borrow_mut().push((old, previous));
        FontEffectHandle(old)
    }
    fn restore_font_effect(&self, old: FontEffectHandle) {
        let mut saved = self.saved_effects.borrow_mut();
        let index = saved
            .iter()
            .rposition(|(handle, _)| *handle == old.0)
            .unwrap_or_else(|| panic!("menu font-effect handle was not saved"));
        self.current().set_font_effect(saved.remove(index).1);
    }
    fn font_leading(&self) -> i16 {
        self.font().leading()
    }
    fn set_context_clip_rect(&self, r: Rect) {
        self.current().set_clip(rect(r));
    }
    fn fill_rect(&self, r: Rect) {
        let current = self.current();
        current.fill_rectangle(current.foreground(), rect(r));
    }
    fn draw_rect(&self, r: Rect) {
        let current = self.current();
        current.draw_rectangle(current.foreground(), rect(r));
    }
    fn draw_point(&self, p: Point) {
        let current = self.current();
        current.draw_point(current.foreground(), point(p));
    }
    fn draw_stamp(&self, s: Stamp) {
        if let Some(current) = self.current.borrow().as_ref() {
            current.stamp_frame(
                uqm_engine::graphics::drawable::FrameId::from_bits(&self.renderer, s.frame),
                point(s.origin),
            );
        }
    }
    fn draw_filled_stamp(&self, s: Stamp) {
        let current = self.current();
        current.draw_filled_stamp(
            &ContextFrame::retain(
                &self.renderer,
                uqm_engine::graphics::drawable::FrameId::from_bits(&self.renderer, s.frame),
            ),
            point(s.origin),
            current.foreground(),
        );
    }
    fn draw_text(&self, t: &TextDraw) {
        let current = self.current();
        current.draw_text(
            &self.font(),
            t.text.as_bytes(),
            point(t.baseline),
            match t.align {
                Align::Left => uqm_engine::graphics::geometry::TextAlign::Left,
                Align::Center => uqm_engine::graphics::geometry::TextAlign::Center,
                Align::Right => uqm_engine::graphics::geometry::TextAlign::Right,
            },
            current.foreground(),
        );
    }
    fn abs_frame(&self, f: FrameId, i: u16) -> FrameId {
        uqm_engine::graphics::drawable::FrameId::from_bits(&self.renderer, f)
            .at(i)
            .bits()
    }
    fn rel_frame(&self, f: FrameId, i: i16) -> FrameId {
        uqm_engine::graphics::drawable::FrameId::from_bits(&self.renderer, f)
            .relative(i)
            .bits()
    }
    fn inc_frame(&self, f: FrameId) -> FrameId {
        self.rel_frame(f, 1)
    }
    fn dec_frame(&self, f: FrameId) -> FrameId {
        self.rel_frame(f, -1)
    }
    fn frame_count(&self, f: FrameId) -> u16 {
        uqm_engine::graphics::drawable::FrameId::from_bits(&self.renderer, f).count()
    }
    fn frame_index(&self, f: FrameId) -> u16 {
        uqm_engine::graphics::drawable::FrameId::from_bits(&self.renderer, f).index()
    }
    fn play_frame(&self) -> FrameId {
        self.play.frame().bits()
    }
    fn batch(&self) {
        self.current().renderer().batch();
    }
    fn unbatch(&self) {
        self.current().renderer().unbatch();
    }
    fn clear_drawable(&self) {
        self.current().clear();
    }
    fn set_transition_source_none(&self) {
        self.current().transition_source(None);
    }
    fn screen_transition(&self, _kind: i32) {
        self.current().transition(&self.input, None);
    }
    fn set_flash(&self, target: FlashTarget) {
        if matches!(target, FlashTarget::Off) || (target == FlashTarget::Menu3do && self.pc_menu) {
            *self.highlight.context.borrow_mut() = None;
            return;
        }
        let screen = self.context(ContextId::Screen);
        match target {
            FlashTarget::Menu3do | FlashTarget::MenuAny => {
                let clip = self.context(ContextId::Status).clip_rect();
                crate::ui::sis::set_flash_rect(
                    &self.highlight,
                    screen,
                    clip,
                    Some(uqm_engine::graphics::geometry::Rect {
                        corner: uqm_engine::graphics::geometry::Point {
                            x: (self.dimensions.0 - 60) as i16 - clip.corner.x,
                            y: (self.dimensions.1 - 56) as i16 - clip.corner.y,
                        },
                        extent: uqm_engine::graphics::geometry::Extent {
                            width: 56,
                            height: 53,
                        },
                    }),
                );
            }
            FlashTarget::Rect(r) => crate::ui::sis::set_flash_rect(
                &self.highlight,
                screen,
                self.current().clip_rect(),
                Some(rect(r)),
            ),
            FlashTarget::Off => unreachable!(),
        }
    }
    fn pre_update_flash(&self) {
        self.highlight.pre_update_flash_rect();
    }
    fn post_update_flash(&self) {
        self.highlight.post_update_flash_rect();
    }
    fn game_string(&self, index: i32) -> String {
        self.text
            .text(
                usize::try_from(index).unwrap_or_else(|e| panic!("invalid menu string index: {e}")),
            )
            .unwrap_or(c"")
            .to_string_lossy()
            .into_owned()
    }
}
