//! The circle that any colour can be chosen from.

use nimb_core::look::{Colour, colour_wheel};
use nimb_ui::{Colours, Settings};
use slint::{Color, ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

/// Points of the circle, and of the small one on the button for it. The same as in
/// colour-wheel.slint and wheel-options.slint.
const COLOUR_WHEEL: f32 = 136.0;
const RAINBOW: f32 = 22.0;

pub fn connect(window: &Settings) {
    let colours = window.global::<Colours>();
    // Small, so it is sharp enough on every display.
    colours.set_rainbow(picture(RAINBOW * 2.0));
    colours.on_written(|shown| stored(shown).to_string().into());
    let window = window.as_weak();
    colours.on_want_wheel(move |wanted| {
        let Some(window) = window.upgrade() else { return };
        let scale = window.window().scale_factor();
        let picture = wanted.then(|| picture(COLOUR_WHEEL * scale));
        window.global::<Colours>().set_wheel(picture.unwrap_or_default());
    });
}

pub fn stored(colour: Color) -> Colour {
    Colour([colour.red(), colour.green(), colour.blue()])
}

/// All colours in a circle that is so many pixels wide.
fn picture(side: f32) -> Image {
    let side = side.round().max(1.0) as u32;
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(side, side);
    pixels.make_mut_bytes().copy_from_slice(&colour_wheel(side as usize));
    Image::from_rgba8_premultiplied(pixels)
}

#[cfg(test)]
mod tests {
    use nimb_core::wheel::COLOURS;

    use super::*;
    use crate::controller::colour;

    #[test]
    fn colours_come_back_as_they_went() {
        for wanted in COLOURS.into_iter().chain(Colour::ALL) {
            assert_eq!(stored(colour(wanted)), wanted);
        }
        let size = picture(COLOUR_WHEEL * 1.5).size();
        assert_eq!((size.width, size.height), (204, 204));
    }
}
