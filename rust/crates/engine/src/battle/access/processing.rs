//! Checked mutations used by the ordered element processing pass.

use crate::battle::{Cx, ElementId};
use crate::graphics::geometry::Point;

impl Cx<'_> {
    pub fn set_intersect_origin(&mut self, id: ElementId, point: Point) {
        self.kernel
            .elements
            .record_mut(id)
            .intersect_control
            .intersect_stamp
            .origin = point;
    }

    pub fn copy_current_image_to_next(&mut self, id: ElementId) {
        super::observe_copy(
            &self.kernel.trace,
            id,
            id,
            crate::collections::observation::ImageCopy::CurrentToNext,
        );
        let record = self.kernel.elements.record_mut(id);
        record.state.next.image = record.state.current.image.clone();
    }

    pub fn reset_elements(&mut self) {
        self.kernel
            .trace
            .record(|| crate::collections::observation::Event::ResetPool);
        self.kernel.elements.reinit();
    }
}
