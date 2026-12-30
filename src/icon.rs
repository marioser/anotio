//! Tray icons, drawn here so that no image files or decoders are needed.

use tray_icon::Icon;

const SIZE: u32 = 44;
/// The six bars of assets/barra-menu.svg, as x, y, width and height in its 18x18 box. Their ends are round.
const BARS: [[f32; 4]; 6] = [
    [3.0, 6.0, 2.5, 3.5],
    [7.75, 1.5, 2.5, 8.0],
    [12.5, 6.0, 2.5, 3.5],
    [3.0, 11.0, 2.5, 5.5],
    [7.75, 11.0, 2.5, 2.5],
    [12.5, 11.0, 2.5, 5.5],
];

/// macOS uses it as a template and tints it for the light or dark bar; Windows shows the colour as it is.
pub fn idle() -> Icon {
    draw(if cfg!(target_os = "macos") { [0, 0, 0] } else { [64, 156, 255] })
}

pub fn recording() -> Icon {
    draw([244, 122, 104])
}

fn draw(color: [u8; 3]) -> Icon {
    Icon::from_rgba(pixels(color), SIZE, SIZE).expect("fixed size icon")
}

fn pixels(color: [u8; 3]) -> Vec<u8> {
    let scale = SIZE as f32 / 18.0;
    (0..SIZE * SIZE)
        .flat_map(|i| {
            // The centre of the pixel, in the units of the drawing.
            let (x, y) = (((i % SIZE) as f32 + 0.5) / scale, ((i / SIZE) as f32 + 0.5) / scale);
            let alpha = BARS.iter().fold(0f32, |most, [left, top, width, height]| {
                let radius = width / 2.0;
                let distance = (x - left - radius).hypot(y - y.clamp(top + radius, top + height - radius)) - radius;
                most.max((0.5 - distance * scale).clamp(0.0, 1.0))
            });
            [color[0], color[1], color[2], (alpha * 255.0) as u8]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_has_its_bars_and_the_gaps_between_them() {
        let image = pixels([1, 2, 3]);
        let alpha = |x: f32, y: f32| {
            let at = |v: f32| (v * SIZE as f32 / 18.0) as usize;
            image[(at(y) * SIZE as usize + at(x)) * 4 + 3]
        };
        assert_eq!(image.len(), (SIZE * SIZE * 4) as usize);
        for [left, top, width, height] in BARS {
            assert_eq!(alpha(left + width / 2.0, top + height / 2.0), 255);
        }
        assert_eq!(alpha(6.6, 8.0), 0);
        assert_eq!(alpha(9.0, 10.25), 0);
        assert_eq!(alpha(0.5, 0.5), 0);
    }
}
