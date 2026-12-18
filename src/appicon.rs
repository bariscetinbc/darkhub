// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
//! DarkHub's own icon, built into the program: for its windows, the tray and notifications.
//! Every size comes from `assets/icon.png`, drawn by `tools/icon.py`.

use image::imageops::FilterType;

const PNG: &[u8] = include_bytes!("../assets/icon.png");

/// The icon as RGBA dots, `size` wide and high.
pub fn rgba(size: u32) -> Option<Vec<u8>> {
    let full = image::load_from_memory_with_format(PNG, image::ImageFormat::Png).ok()?;
    Some(full.resize_exact(size, size, FilterType::Lanczos3).into_rgba8().into_raw())
}

/// For a window's title bar and the task bar.
pub fn window_icon() -> Option<tao::window::Icon> {
    tao::window::Icon::from_rgba(rgba(128)?, 128, 128).ok()
}

/// The icon as a file (kept beside DarkHub's data), for the parts of a desktop that only take a
/// file's name: notifications and start-with-the-system.
pub fn file() -> String {
    let path = crate::config::data_dir().join("icon.png");
    if std::fs::read(&path).map(|old| old != PNG).unwrap_or(true) {
        let _ = std::fs::create_dir_all(crate::config::data_dir());
        if std::fs::write(&path, PNG).is_err() {
            return "darkhub".into();
        }
    }
    path.display().to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_is_red_on_black() {
        let (n, px) = (64usize, super::rgba(64).expect("the icon can be read"));
        let at = |x: usize, y: usize| <[u8; 4]>::try_from(&px[(y * n + x) * 4..][..4]).unwrap();
        // The ring, left of the middle; the plate, near the top edge; nothing in the very corner.
        let [r, g, b, a] = at(16, 32);
        assert!(r > 180 && g < 90 && b < 90 && a == 255);
        let [r, g, b, a] = at(32, 6);
        assert!(r < 30 && g < 30 && b < 30 && a == 255);
        assert_eq!(at(0, 0)[3], 0);
    }
}
