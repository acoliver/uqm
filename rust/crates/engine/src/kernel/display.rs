//! The kernel's display resources: the screen, the drawing contexts and the
//! frames the status display draws from.

use std::ffi::CStr;

use crate::graphics::context::{ContextId, ContextLease, LoadedContext};
use crate::graphics::drawable::{ContextFrame, FrameId, LoadedDrawable};
use crate::graphics::geometry::{Extent, Point, Rect};
use crate::graphics::palette_cycle::PaletteCycle;
use crate::graphics::state::{SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::kernel::Kernel;
use crate::math::battle_types::STATUS_WIDTH;

/// The status display's distance from the screen edge.
const SAFE_X: i32 = 0;
const SAFE_Y: i32 = 0;

fn create_context(
    renderer: &crate::graphics::renderer::Renderer,
    name: &'static CStr,
) -> Option<ContextId> {
    Some(LoadedContext::create(renderer, name).into_id())
}

/// Release a context the kernel owns by id.
fn destroy_context(
    renderer: &crate::graphics::renderer::Renderer,
    context: &mut Option<ContextId>,
) {
    drop(
        context
            .take()
            .map(|context| LoadedContext::from_id(renderer, context)),
    );
}

/// Release a drawable the kernel owns by its first frame.
fn destroy_frame(renderer: &crate::graphics::renderer::Renderer, frame: &mut FrameId) {
    drop(LoadedDrawable::from_frame(renderer, std::mem::take(frame)));
}

fn load_frame(
    renderer: &crate::graphics::renderer::Renderer,
    content: &crate::resource::Content,
    resource: &CStr,
) -> Result<FrameId, crate::resource::AssetLoadError> {
    LoadedDrawable::load(renderer, content, resource).map(LoadedDrawable::into_frame)
}

impl Kernel {
    /// Create the screen context and display.
    pub fn open_screen(&mut self) -> bool {
        self.screen_context = create_context(&self.renderer, c"ScreenContext");
        let (width, height) = crate::graphics::state::screen_dimensions();
        (self.screen_width, self.screen_height) = (width as i16, height as i16);
        self.screen = LoadedDrawable::display(&self.renderer, 3).into_frame();
        let screen = ContextLease::require(&self.renderer, self.screen_context);
        screen.set_frame(ContextFrame::retain(&self.renderer, self.screen));
        screen.target().replace_hotspot(Point { x: 0, y: 0 });
        true
    }

    /// Release the screen display and context and stop the video player.
    pub fn close_screen(&mut self) {
        destroy_frame(&self.renderer, &mut self.screen);
        destroy_context(&self.renderer, &mut self.screen_context);
        crate::video::legacy::stop_player();
    }

    /// Make `colortable.main` the active colour map.
    pub fn load_main_colormap(&mut self) -> Result<(), crate::resource::AssetLoadError> {
        let map = PaletteCycle::load(&self.content(), c"colortable.main")?;
        map.apply(&self.renderer);
        Ok(())
    }

    /// Create the status, space and off-screen contexts; the status context is
    /// clipped to the status display.
    pub fn create_contexts(&mut self) -> bool {
        self.status_context = create_context(&self.renderer, c"StatusContext");
        let status = ContextLease::require(&self.renderer, self.status_context);
        status.set_frame(ContextFrame::retain(&self.renderer, self.screen));
        status.set_clip(Rect {
            corner: Point {
                x: (SCREEN_WIDTH - STATUS_WIDTH - SAFE_X) as i16,
                y: SAFE_Y as i16,
            },
            extent: Extent {
                width: STATUS_WIDTH as i16,
                height: (SCREEN_HEIGHT - 2 * SAFE_Y) as i16,
            },
        });
        self.space_context = create_context(&self.renderer, c"SpaceContext");
        self.off_screen_context = create_context(&self.renderer, c"OffScreenContext");
        true
    }

    pub fn destroy_contexts(&mut self) {
        destroy_context(&self.renderer, &mut self.off_screen_context);
        destroy_context(&self.renderer, &mut self.space_context);
        destroy_context(&self.renderer, &mut self.status_context);
    }

    /// Load the activity and status frames.
    pub fn load_status_frames(&mut self) -> Result<(), crate::resource::AssetLoadError> {
        self.activity_frame = load_frame(&self.renderer, &self.content(), c"graphics.activity")?;
        self.status_frame = load_frame(&self.renderer, &self.content(), c"graphics.status")?;
        Ok(())
    }

    pub fn release_status_frames(&mut self) {
        destroy_frame(&self.renderer, &mut self.status_frame);
        destroy_frame(&self.renderer, &mut self.activity_frame);
    }
}
