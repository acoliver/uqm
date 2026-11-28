# U04 renderer implementation decisions

U04 remains one delivery under #1029. This document records preparation, not acceptance. The implementation base is `a5caaab94851d3e52166a480b87b84b8cf82bf3a`.

## Coordination boundary

The U03 source inspected at `b032135fdb576369c4a4d4a9b63162d58852e650` has moved the driver to `rust/crates/modes/src/input/driver.rs`. Its `input/frame.rs` declares `PresentationBoundary::{LoopEntry, CallbackComplete}` and implements `notify_present` as drain followed by swap. These requests preserve the nested first-frame and terminating callback order. U04 owns the renderer side of that operation, not admission, callback scheduling or pacing. Do not edit the driver. Integrate the frame adapter only after #1040 lands, against its actual merged tree. Rebase for U05 movie-output and U06 kernel/campaign overlap.

## Renderer and retained work

Replace the `GRAPHICS` thread-local and highlight scheduler thread-local with an explicitly owned, non-Send renderer. Keep device ownership on the application lifetime, separate from campaign resource release. The application already owns Game; its renderer must be a separate field from World and Kernel so a drawing operation can borrow renderer state without borrowing mutable campaign state or taking a second Kernel borrow. Thread the renderer through Cx and mode/resource admission, including fixture entry points. Do not install a process getter or move the same selected-context registry into another global.

Use explicit context/target parameters for drawing. Context views carry clip, font, colors, effect and destination; operations must not select an ambient context as a side effect. Migrate `graphics::menu` callers and scoped restore helpers to those views in the same PR, then remove selection storage and the facade. Preserve integer coordinate, frame wrapping, raster and collision-mask algorithms.

Keep cheap IDs where gameplay records and observation need identity. Resolve them through their renderer owner, reject foreign or stale handles, and keep observation ordinals independent of allocation addresses. An immediate RAM operation borrows its source and destination. A queued screen draw retains its image, palette and glyph inputs; screen capture retains its destination. Retention must preserve live-source mutation semantics before drain, not replace a mutable image by an enqueue-time pixel copy. Asset/context destruction must not call back into a mutably borrowed renderer.

The first unblocked deletion is `DrawCommand::DeleteData`. Each `FontChar` already contains a cloned `Glyph`, whose alpha bytes are an Arc. Font layout and immediate raster paths also retain or borrow those bytes directly. Retiring a font therefore does not need one deletion command per glyph. The new live-context regression drops font, context and display owners before drain, verifies the queued alpha bytes remain live, checks exact destination pixels after drain, and checks retirement on both drain and purge. Image deletion still needs a retained-image representation before it can be removed.

## Drain, commit, capture and reconfigure

Drain executes only visible FIFO work. A callback is removed from the queue before calling out, with renderer borrows ended; work it appends remains eligible in the same drain. Preserve nested batch visibility and capacity pressure: end batching, drain the prefix without the drain's final swap, then enqueue the tail. A queued reconfigure may itself publish, so no-final-swap does not mean every command is forbidden to present.

Commit drains then publishes at U03's existing boundaries, including loop entry and the final callback. Keep screen dirty-box, fade and transition suppression rules. Engine composition chooses main, clipped transition, black/white fade, then the unfaded system box. SDL retains upload, scaling, scanlines, selected readback and swap. Do not combine layer pixels on the CPU or reuse textures without equivalence and allocation evidence. `PresentedFrame` remains composed readback, distinct from internal capture and OS window evidence.

Take publication observers out of renderer storage before calling them. Snapshot immutable frame inputs or split disjoint storage so capture callbacks and presented notifications do not run under an active renderer-state borrow. Reconfigure remains an ordered queue barrier and preserves the existing fallback-to-previous-mode policy. Session shutdown drops hidden draws and callbacks as well as visible work, then releases renderer/device ownership in the acquired-service order.

## Text and binary boundaries

Make malformed BINTAB structure and truncated text separate parser corrections before changing representation. `getstr::table_from_binary` currently indexes unchecked headers and splits unchecked lengths; its existing malformed-input test expects a panic. The correction needs a failing regression through `load_binary_table`, then typed errors with resource path and original cause. Check count/extra-word/length arithmetic and available bytes before allocation. Preserve empty entries, lengths above 65535 and embedded NUL bytes in binary data.

The text loader currently accepts bytes and counts the decoder's valid prefix. Preserve shipped glyph metrics and NUL boundaries, while reporting malformed/truncated file text at admission rather than silently shortening it. Do not apply Unicode validation to BINTAB or saved byte names. Keep the legacy non-scalar decoder contract separate from validated Unicode file text. Store validation once and lend text views to measuring/drawing callers; migrate their CStr conversions together. Replace address-derived table identity and all observer consumers without changing projected parity bytes.

## Qualification remaining

The two unchanged parent tests each passed individually on a5caaab9 in hosted run 46195302034 (head 5d342543f); draft 46195302123 also passed. The temporary discovery workflow is deleted. The glyph retirement regression and all implementation code need hosted compilation and tests. Add coverage for immediate RAM versus queued screen draw; source and capture-destination owner drop; stale/foreign IDs; callback append/reentry; nested/capacity drain; reconfigure; shipped glyph/indexed alpha/key/mask/scale/spacing vectors; palette/fade/system-box order; independent renderers; and shutdown with hidden work.

Map every PLAN U04 Accept/Delete item to passing hosted tests or a zero-result deletion search before ready. Require fmt, quality, clippy, tests, coverage, release and exact parity with no golden updates. Require selected three-platform recordings when policy triggers them. Integrated U01-U05 native-window evidence remains an orchestrator milestone. No local Cargo or native runs; OCR review skipped per Andrew 2026-10-09.

## Implemented preparation after parent characterization

The parser correction is isolated in e78615fc7. BINTAB parsing now checks the header, length vector, extra-word range and each payload before slicing, with typed BinaryTableError causes retained under FileError and the resource path. The text and conversation file loaders validate joined entry bytes before constructing a table, returning TextLoadError::Encoding with the original Utf8Error. Validation occurs after line chunks join, and stops at the file loader's existing NUL boundary. Binary entries and the legacy decoder remain unchanged. Text tables now retain terminated entry storage once, rather than reconstructing CStr views on every lookup; generated byte-label construction retains its existing decoder behavior.

CommittedFrame snapshots only the main screen and an active transition screen before device publication. Layer order and integer alpha math are unchanged; the system box shares the immutable main snapshot. Device publication and capture callbacks run outside the graphics-state borrow, then the display is restored before the presented callback. These snapshots copy pixels and introduce no texture reuse or CPU layer composition. No performance improvement is claimed. The full renderer ownership migration still needs to make device borrowing explicit; the interim display handoff is not acceptance of the renderer lifetime design.

Queue purge now removes commands before dropping their captured owners, so destruction can release graphics leases without reentering an active state borrow. It continues through deletion work produced by those drops. Shutdown purges both visible and hidden commands before releasing screens and the display. New regressions exercise capture-time drawing with stable committed pixels, callback-appended work, black/white fade and system-box order, callback-held context/image destruction, and hidden-work shutdown. These changes await hosted compilation and tests.
