// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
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

    /// DarkHub's icon, with a white dot in the corner while something is unread.
    fn icon(unread: bool) -> ksni::Icon {
        let size = 64i32;
        let mut data = crate::appicon::rgba(size as u32).unwrap_or_else(|| vec![0; (size * size * 4) as usize]);
        for (i, px) in data.chunks_exact_mut(4).enumerate() {
            if unread {
                let (x, y) = ((i as i32 % size) as f32 - 50.0, (i as i32 / size) as f32 - 13.0);
                let d = (x * x + y * y).sqrt();
                if d < 11.0 {
                    px.copy_from_slice(&[255, 255, 255, 255]);
                } else if d < 14.0 {
                    px.copy_from_slice(&[5, 5, 5, 255]);
                }
            }
            px.rotate_right(1); // RGBA to ARGB, the tray's order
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


pub use imp::Tray;
