use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use rqrr::{Grid, SimpleGrid};

const LINK: &str = "tg://login?token=";
const SMALLEST: usize = 21;
const LARGEST: usize = 57;
const CONTRAST: u8 = 100;

pub struct LoginCode {
    size: usize,
    luma: Vec<u8>,
}

impl LoginCode {
    pub const READ: &str = "(() => { const code = document.querySelector('canvas[class*=qrCanvasIn]'); if (!code || code.width !== code.height) return ''; const { data } = code.getContext('2d').getImageData(0, 0, code.width, code.height); let luma = ''; for (let i = 0; i < data.length; i += 4) luma += String.fromCharCode((data[i] * 3 + data[i + 1] * 6 + data[i + 2]) / 10); return btoa(luma); })()";

    pub fn decode(encoded: &str) -> Option<Self> {
        let luma = STANDARD.decode(encoded).ok()?;
        let size = luma.len().isqrt();
        (size > 0 && size * size == luma.len()).then_some(Self { size, luma })
    }

    pub fn token(&self) -> Option<Vec<u8>> {
        let background = self.luma[0];
        let is_ink = |x: usize, y: usize| self.luma[y * self.size + x].abs_diff(background) > CONTRAST;
        let is_used = |line: &usize| (0..self.size).any(|x| is_ink(x, *line));
        let first = (0..self.size).find(is_used)?;
        let length = (0..self.size).rfind(is_used)? + 1 - first;
        (SMALLEST..=LARGEST).step_by(4).find_map(|modules| {
            let center = |module: usize| first + (2 * module + 1) * length / (2 * modules);
            let grid = SimpleGrid::from_func(modules, |x, y| is_ink(center(x), center(y)));
            let (_, link) = Grid::new(grid).decode().ok()?;
            URL_SAFE_NO_PAD.decode(link.strip_prefix(LINK)?.trim_end_matches('=')).ok()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODULE: usize = 6;

    fn picture(dark: u8, light: u8) -> LoginCode {
        let modules: Vec<_> = include_str!("login_code.txt").lines().map(str::as_bytes).collect();
        let size = (modules.len() + 2) * MODULE;
        let is_dark = |x: usize, y: usize| {
            let row = (y / MODULE).checked_sub(1).and_then(|y| modules.get(y));
            row.zip((x / MODULE).checked_sub(1)).and_then(|(row, x)| row.get(x)) == Some(&b'#')
        };
        let luma = (0..size * size).map(|at| if is_dark(at % size, at / size) { dark } else { light }).collect();
        LoginCode { size, luma }
    }

    #[test]
    fn the_token_is_read_in_light_and_dark_themes() {
        let token: Vec<u8> = [0xfb, 0xff].into_iter().chain(1..=32).collect();
        assert_eq!(picture(0, 255).token(), Some(token.clone()));
        assert_eq!(picture(255, 35).token(), Some(token));
    }

    #[test]
    fn anything_else_is_ignored() {
        assert!(LoginCode::decode("").is_none());
        assert!(LoginCode::decode("AAAA").is_none());
        assert!(LoginCode { size: 100, luma: vec![255; 10_000] }.token().is_none());
    }
}
