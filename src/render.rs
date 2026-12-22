use crate::{Error, Outcome, Profile, Slide};
use base64::{Engine, engine::general_purpose::STANDARD};

const FONT: &[u8] = include_bytes!("../assets/font.bin");
type Ink = [u8; 3];

pub fn png(profile: Profile, slide: &Slide, now: u64) -> Outcome<String> {
    let (width, height) = profile.size();
    let mono = profile.mono();
    let (bg, fg, accent, muted) = if mono {
        ([255; 3], [0; 3], [0; 3], [85; 3])
    } else {
        (
            [21, 18, 15],
            [255, 244, 229],
            [255, 156, 49],
            [204, 184, 158],
        )
    };
    let channels = if mono { 1 } else { 3 };
    let mut c = Canvas {
        width,
        height,
        channels,
        pixels: bg[..channels].repeat(width * height),
    };
    let scale = (width / 225).max(1);
    let margin = 12 * scale;
    let title = match slide {
        Slide::Price { .. } => "Bitcoin price",
        Slide::Quote(_) => "Satoshi Nakamoto",
        Slide::Wallet(_) => "Wallet history",
    };
    c.text(margin, 8 * scale, title, scale, accent);
    let timestamp = match slide {
        Slide::Wallet(history) => history.updated,
        _ => now,
    };
    let clock = format!(
        "{:02}:{:02} UTC",
        timestamp / 3600 % 24,
        timestamp / 60 % 60
    );
    c.text(
        width - margin - text_width(&clock) * scale,
        8 * scale,
        &clock,
        scale,
        muted,
    );
    c.rect(margin, 28 * scale, width - 2 * margin, scale, accent);
    let space = width - 2 * margin;
    match slide {
        Slide::Price { price, currency } => {
            let value = format!("{price:.2}");
            let large = (space / text_width(&value)).min(height / 26).max(1);
            c.center(height / 2 - 7 * large, &value, large, fg);
            c.center(
                height - 26 * scale,
                &format!("{currency} per BTC"),
                scale,
                accent,
            );
        }
        Slide::Quote(text) => {
            let top = 31 * scale;
            for size in (1..=scale * 3).rev() {
                let lines = wrap(text, space / size);
                let block = lines.len() * size * 16;
                if block <= height - top - margin
                    && lines.iter().all(|line| text_width(line) * size <= space)
                {
                    for (i, line) in lines.iter().enumerate() {
                        c.text(
                            margin,
                            top + (height - top - block) / 2 + i * size * 16,
                            line,
                            size,
                            fg,
                        );
                    }
                    break;
                }
            }
        }
        Slide::Wallet(history) => {
            let values = &history.sats;
            let max = *values.iter().max().unwrap_or(&0);
            let min = *values.iter().min().unwrap_or(&0);
            let label = format!("{} sats", values[29]);
            let size = (space / text_width(&label)).clamp(1, scale * 2);
            c.text(margin, 32 * scale, &label, size, fg);
            let bottom = height - 29 * scale;
            let range = (i128::from(max) - i128::from(min)).max(1);
            for (day, value) in values.iter().enumerate() {
                let change = i128::from(*value) - i128::from(min);
                let h = scale * 4 + (change * (bottom - 69 * scale) as i128 / range) as usize;
                let x = margin + space * day / values.len();
                let color = if day == 29 { accent } else { muted };
                c.rect(x, bottom - h, space / values.len() - scale, h, color);
            }
            c.text(margin, bottom + 4 * scale, "30 days", scale, muted);
            c.text(
                width - margin - text_width("Today") * scale,
                bottom + 4 * scale,
                "Today",
                scale,
                fg,
            );
        }
    }
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, width as u32, height as u32);
    encoder.set_color(if mono {
        png::ColorType::Grayscale
    } else {
        png::ColorType::Rgb
    });
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_deflate_compression(png::DeflateCompression::Level(1));
    encoder.set_filter(png::Filter::NoFilter);
    let error = |_| Error(500, "Image encoding failed.");
    encoder
        .write_header()
        .map_err(error)?
        .write_image_data(&c.pixels)
        .map_err(error)?;
    if data.len() > 512 * 1024 {
        return Err(Error(500, "Image exceeds the download limit."));
    }
    Ok(STANDARD.encode(data))
}

struct Canvas {
    width: usize,
    height: usize,
    channels: usize,
    pixels: Vec<u8>,
}

impl Canvas {
    fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, color: Ink) {
        if x >= self.width {
            return;
        }
        let count = w.min(self.width - x) * self.channels;
        for row in y..self.height.min(y + h) {
            let offset = (row * self.width + x) * self.channels;
            for pixel in self.pixels[offset..offset + count].chunks_exact_mut(self.channels) {
                pixel.copy_from_slice(&color[..self.channels]);
            }
        }
    }

    fn text(&mut self, mut x: usize, y: usize, text: &str, scale: usize, ink: Ink) {
        for byte in text.bytes() {
            let glyph = glyph(byte);
            for (line, row) in glyph[1..].chunks_exact(2).enumerate() {
                let mut bits = u16::from_be_bytes([row[0], row[1]]);
                while bits != 0 {
                    let col = bits.leading_zeros() as usize;
                    self.rect(x + col * scale, y + line * scale, scale, scale, ink);
                    bits &= !(0x8000 >> col);
                }
            }
            x += glyph[0] as usize * scale;
        }
    }

    fn center(&mut self, y: usize, text: &str, scale: usize, ink: Ink) {
        self.text(
            self.width.saturating_sub(text_width(text) * scale) / 2,
            y,
            text,
            scale,
            ink,
        );
    }
}

fn glyph(byte: u8) -> &'static [u8] {
    let offset = usize::from(byte.clamp(32, 126) - 32) * 33;
    &FONT[offset..offset + 33]
}

fn text_width(text: &str) -> usize {
    text.bytes().map(|b| glyph(b)[0] as usize).sum()
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().unwrap();
        if !line.is_empty() && text_width(line) + text_width(" ") + text_width(word) > width {
            lines.push(word.to_string());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines
}
