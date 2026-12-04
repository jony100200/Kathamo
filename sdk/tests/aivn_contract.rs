//! Optional pack is available through the SDK only when explicitly enabled.
#![cfg(feature = "aivn")]
use kathamo::aivn::{halftone, speed_lines};
use kathamo::prelude::*;

#[test]
fn optional_effects_use_the_standard_command_buffer() {
    let mut cmd = CommandBuffer::default();
    let bounds = Rect::from_min_size(Vec2::ZERO, Vec2::new(160.0, 120.0));
    halftone(&mut cmd, bounds, 12.0, 2.0, Color::WHITE);
    speed_lines(
        &mut cmd,
        bounds,
        Vec2::new(80.0, 60.0),
        24,
        20.0,
        Color::WHITE,
    );
    assert!(cmd.commands().len() > 26);
    assert!(matches!(cmd.commands().last(), Some(DrawCommand::ClipPop)));
}
