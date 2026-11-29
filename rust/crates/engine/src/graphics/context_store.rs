//! The context store: creation, release and the drawing state each context
//! carries (context.c).
use super::*;

impl Graphics {
    pub(crate) fn context(&self, context: ContextId) -> &Context {
        self.contexts
            .entries
            .get(&context.0)
            .unwrap_or_else(|| panic!("context {context:?} was released"))
    }

    pub(crate) fn context_mut(&mut self, context: ContextId) -> &mut Context {
        self.contexts
            .entries
            .get_mut(&context.0)
            .unwrap_or_else(|| panic!("context {context:?} was released"))
    }

    /// C: `CreateContextAux`.
    pub(crate) fn create_context(&mut self, name: &'static CStr) -> ContextId {
        #[cfg(not(feature = "debug-process"))]
        let _ = name;
        self.contexts.next += 1;
        let id = NonZeroU64::new(self.contexts.next).unwrap_or_else(|| unreachable!());
        self.contexts.entries.insert(
            id,
            Context {
                fg_color: FORE,
                bg_color: BACK,
                mode: MODE,
                fg_frame: FrameId::NULL,
                font: None,
                clip: Rect::default(),
                font_effect: FrameId::NULL,
                font_backing: None,
                backing_flags: 0,
                #[cfg(feature = "debug-process")]
                name,
                held_target: FrameId::NULL,
                held_font: None,
                held_effect: FrameId::NULL,
                leases: 1,
            },
        );
        self.contexts.order.push(ContextId(id));
        ContextId(id)
    }

    /// C: `SetContextFGFrame`.
    pub(crate) fn set_context_fg_frame(&mut self, context: ContextId, frame: FrameId) -> FrameId {
        std::mem::replace(&mut self.context_mut(context).fg_frame, frame)
    }

    /// C: `SetContextFont`.
    pub(crate) fn set_context_font(
        &mut self,
        context: ContextId,
        font: Option<FontId>,
    ) -> Option<FontId> {
        let context = self.context_mut(context);
        context.backing_flags |= BACKING_DIRTY;
        std::mem::replace(&mut context.font, font)
    }

    /// C: `SetContextForeGroundColor`.
    pub(crate) fn set_foreground(&mut self, context: ContextId, color: Color) -> Color {
        let context = self.context_mut(context);
        let old = context.fg_color;
        if old != color {
            context.fg_color = color;
            if context.backing_flags & BACKING_IMAGE == 0 {
                context.backing_flags |= BACKING_DIRTY;
            }
        }
        old
    }

    /// C: `SetContextBackGroundColor`.
    pub(crate) fn set_background(&mut self, context: ContextId, color: Color) -> Color {
        std::mem::replace(&mut self.context_mut(context).bg_color, color)
    }

    /// C: `SetContextDrawMode`.
    pub(crate) fn set_draw_mode(&mut self, context: ContextId, mode: DrawMode) -> DrawMode {
        std::mem::replace(&mut self.context_mut(context).mode, mode)
    }

    pub(super) fn foreground_rect(&self, context: ContextId) -> Rect {
        let frame = self.context(context).fg_frame;
        Rect {
            corner: Point::default(),
            extent: if frame.is_null() {
                Extent::zero()
            } else {
                self.frame(frame).bounds
            },
        }
    }

    /// C: `SetContextClipRect`; `None` clears the clip. A clip equal to the
    /// frame's whole area is no clip.
    pub(crate) fn set_clip(&mut self, context: ContextId, rect: Option<Rect>) {
        let foreground = self.foreground_rect(context);
        let context = self.context_mut(context);
        match rect {
            Some(rect) if rect != foreground => context.clip = rect,
            _ => context.clip.extent.width = 0,
        }
    }

    /// C: `GetContextClipRect`: the clip (or the whole frame) and whether
    /// an explicit clip is set.
    pub(crate) fn clip(&self, context: ContextId) -> (Rect, bool) {
        let clip = self.context(context).clip;
        if clip.extent.width != 0 {
            (clip, true)
        } else {
            (self.foreground_rect(context), false)
        }
    }

    /// C: `SetContextFontEffect`.
    pub(crate) fn set_font_effect(&mut self, context: ContextId, effect: FrameId) -> FrameId {
        let context = self.context_mut(context);
        let old = context.font_effect;
        if effect != old {
            context.font_effect = effect;
            context.backing_flags |= BACKING_DIRTY;
            if effect.is_null() {
                context.backing_flags &= !BACKING_IMAGE;
            } else {
                context.backing_flags |= BACKING_IMAGE;
            }
        }
        old
    }

    /// C: `FixContextFontEffect`: rebuild the font backing image when the
    /// colour, effect or font changed.
    pub(crate) fn fix_font_effect(&mut self, id: ContextId) {
        let context = self.context(id);
        if context.font_backing.is_some() && context.backing_flags & BACKING_DIRTY == 0 {
            return;
        }
        let Some(font) = context.font else {
            return;
        };
        let (width, height) = {
            let font = self.font(font);
            (font.leading_width as i16, font.leading as i16)
        };
        let (old, flags, effect, color) = {
            let context = self.context_mut(id);
            (
                context.font_backing.take(),
                context.backing_flags,
                context.font_effect,
                context.fg_color,
            )
        };
        if let Some(old) = old {
            self.enqueue(DrawCommand::ReleaseImage(old));
        }
        let backing =
            self.images
                .insert(Image::for_screen(i32::from(width), i32::from(height), true));
        if flags & BACKING_IMAGE != 0 {
            let hot = self.frame(effect).hot_spot;
            let source = self
                .frame(effect)
                .image
                .clone()
                .unwrap_or_else(|| panic!("font effect frame has no image"));
            image::draw_into(&mut self.images, &backing, |images, target| {
                image::draw(
                    images,
                    &source,
                    image::Placement::at(-i32::from(hot.x), -i32::from(hot.y)),
                    None,
                    DrawMode::REPLACE,
                    target,
                );
            });
        } else {
            image::draw_into(&mut self.images, &backing, |_, target| {
                image::draw_rect(
                    target,
                    Rect::new(0, 0, width, height),
                    color,
                    DrawMode::REPLACE,
                );
            });
        }
        let context = self.context_mut(id);
        context.font_backing = Some(backing);
        context.backing_flags &= !BACKING_DIRTY;
    }

    /// C: `CopyContextRect`: copy an area of the context's frame into a new
    /// drawable owned by the caller.
    pub(crate) fn copy_context_rect(
        &mut self,
        context: ContextId,
        area: Option<Rect>,
    ) -> Option<DrawableId> {
        let frame = self.context(context).fg_frame;
        if frame.is_null() {
            return None;
        }
        let foreground = self.foreground_rect(context);
        let (mut rect, _) = self.clip(context);
        if let Some(area) = area {
            rect.corner.x = rect.corner.x.wrapping_add(area.corner.x);
            rect.corner.y = rect.corner.y.wrapping_add(area.corner.y);
            rect.extent = area.extent;
        }
        let mut clipped = rect;
        if crate::graphics::bbox::box_intersect(rect, foreground, &mut clipped) == 0 {
            return None;
        }
        Some(if self.frame(frame).kind == FrameKind::Screen {
            self.load_display_pixmap(context, clipped)
        } else {
            self.copy_frame_rect(frame, clipped)
        })
    }

    /// C: `LoadDisplayPixmap` into a new drawable: queue a copy of a screen
    /// area, under `context`'s clip, into its image.
    pub(super) fn load_display_pixmap(&mut self, context: ContextId, area: Rect) -> DrawableId {
        let drawable = self.create_drawable(2 | 4, area.extent.width, area.extent.height, 1);
        let frame = FrameId::new(drawable, 0);
        let image = self
            .frame(frame)
            .image
            .clone()
            .unwrap_or_else(|| unreachable!("a RAM pixmap has an image"));
        self.enqueue_drawing(
            context,
            DrawCommand::CopyToImage {
                image,
                rect: area,
                source: Screen::Main,
            },
        );
        drawable
    }

    /// Hold a live context for a new lease. A context lives while its owner
    /// or any lease does (#961): a lease kept past the owner's release can be
    /// selected and named again. Ids are never reused, so a freed id fails.
    pub(super) fn retain_context(&mut self, context: ContextId) {
        let entry = self
            .contexts
            .entries
            .get_mut(&context.0)
            .unwrap_or_else(|| panic!("context is retired: {context:?}"));
        entry.leases += 1;
    }

    /// Let go of a lease; the last one frees the context.
    pub(super) fn release_context(&mut self, context: ContextId) {
        let entry = self.context_mut(context);
        entry.leases -= 1;
        if entry.leases != 0 {
            return;
        }
        let entry = self
            .contexts
            .entries
            .remove(&context.0)
            .unwrap_or_else(|| unreachable!());
        self.contexts.order.retain(|&live| live != context);
        if let Some(backing) = entry.font_backing {
            self.enqueue(DrawCommand::ReleaseImage(backing));
        }
        self.release_held_frame(entry.held_target);
        self.release_held_font(entry.held_font);
        self.release_held_frame(entry.held_effect);
    }

    /// Hold `frame` as what the lease API keeps for the context's target;
    /// returns the frame held before, for [`Self::release_frame`].
    pub(super) fn hold_target(&mut self, context: ContextId, frame: FrameId) -> FrameId {
        self.retain_frame(frame);
        std::mem::replace(&mut self.context_mut(context).held_target, frame)
    }

    pub(super) fn hold_font(&mut self, context: ContextId, font: Option<FontId>) -> Option<FontId> {
        if let Some(font) = font {
            self.retain_font(font);
        }
        std::mem::replace(&mut self.context_mut(context).held_font, font)
    }

    pub(super) fn hold_effect(&mut self, context: ContextId, frame: FrameId) -> FrameId {
        self.retain_frame(frame);
        std::mem::replace(&mut self.context_mut(context).held_effect, frame)
    }

    pub(super) fn release_held_frame(&mut self, frame: FrameId) {
        self.release_frame(frame);
    }

    pub(super) fn release_held_font(&mut self, font: Option<FontId>) {
        if let Some(font) = font {
            self.release_font(font);
        }
    }
}
