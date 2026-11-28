// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 ZapDark contributors
//! System tray icon (Linux, StatusNotifierItem) with an unread badge and a small menu.

use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq)]
pub enum TrayAction {
    Show,
    OpenAccount(u32),
    Quit,
}

#[derive(Default)]
pub struct Shared {
    pub actions: Vec<TrayAction>,
}

pub type SharedTray = Arc<Mutex<Shared>>;

/// Called after a tray action is queued, to wake whichever window owns the tray.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use ksni::blocking::TrayMethods;

    pub struct ZapTray {
        pub shared: SharedTray,
        pub wake: Waker,
        pub accounts: Vec<(u32, String)>,
        pub unread: u32,
        pub badge: bool,
    }

    impl ZapTray {
        fn push(&self, a: TrayAction) {
            if let Ok(mut s) = self.shared.lock() {
                s.actions.push(a);
            }
            (self.wake)();
        }
    }

    fn icon(unread: bool) -> ksni::Icon {
        let size = 32i32;
        let mut data = Vec::with_capacity((size * size * 4) as usize);
        let c = (size as f32 - 1.0) / 2.0;
        for y in 0..size {
            for x in 0..size {
                let (fx, fy) = (x as f32 - c, y as f32 - c);
                let d = (fx * fx + fy * fy).sqrt();
                // Teal bubble with a dark inner ring, plus a red dot for unread.
                let (bx, by) = (x as f32 - 25.0, y as f32 - 6.0);
                let dot = unread && (bx * bx + by * by).sqrt() < 6.0;
                let px: [u8; 4] = if dot {
                    [255, 0xf1, 0x5c, 0x6d]
                } else if d < 15.0 && d > 9.5 {
                    [255, 0x00, 0xa8, 0x84]
                } else if d <= 9.5 {
                    [255, 0x05, 0x09, 0x0c]
                } else {
                    [0, 0, 0, 0]
                };
                data.extend_from_slice(&px); // ARGB, network byte order
            }
        }
        ksni::Icon { width: size, height: size, data }
    }

    impl ksni::Tray for ZapTray {
        fn id(&self) -> String {
            crate::config::APP_ID.into()
        }
        fn title(&self) -> String {
            if self.unread > 0 {
                format!("{} ({} unread)", crate::config::APP_NAME, self.unread)
            } else {
                crate::config::APP_NAME.into()
            }
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            vec![icon(self.badge && self.unread > 0)]
        }
        fn activate(&mut self, _x: i32, _y: i32) {
            self.push(TrayAction::Show);
        }
        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            use ksni::menu::*;
            let mut items: Vec<ksni::MenuItem<Self>> = vec![StandardItem {
                label: format!("Show {}", crate::config::APP_NAME),
                activate: Box::new(|t: &mut Self| t.push(TrayAction::Show)),
                ..Default::default()
            }
            .into()];
            items.push(MenuItem::Separator);
            for (id, name) in self.accounts.clone() {
                items.push(
                    StandardItem {
                        label: format!("Open {name}"),
                        activate: Box::new(move |t: &mut Self| t.push(TrayAction::OpenAccount(id))),
                        ..Default::default()
                    }
                    .into(),
                );
            }
            items.push(MenuItem::Separator);
            items.push(
                StandardItem {
                    label: "Quit".into(),
                    icon_name: "application-exit".into(),
                    activate: Box::new(|t: &mut Self| t.push(TrayAction::Quit)),
                    ..Default::default()
                }
                .into(),
            );
            items
        }
    }

    pub struct Tray {
        handle: ksni::blocking::Handle<ZapTray>,
    }

    impl Tray {
        pub fn start(shared: SharedTray, wake: Waker, accounts: Vec<(u32, String)>, badge: bool) -> Option<Self> {
            let t = ZapTray { shared, wake, accounts, unread: 0, badge };
            t.spawn().ok().map(|handle| Self { handle })
        }
        pub fn update(&self, accounts: Vec<(u32, String)>, unread: u32, badge: bool) {
            self.handle.update(move |t: &mut ZapTray| {
                t.accounts = accounts;
                t.unread = unread;
                t.badge = badge;
            });
        }
        pub fn stop(&self) {
            self.handle.shutdown();
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use super::*;
    pub struct Tray;
    impl Tray {
        pub fn start(_: SharedTray, _: Waker, _: Vec<(u32, String)>, _: bool) -> Option<Self> {
            None
        }
        pub fn update(&self, _: Vec<(u32, String)>, _: u32, _: bool) {}
        pub fn stop(&self) {}
    }
}

pub use imp::Tray;
