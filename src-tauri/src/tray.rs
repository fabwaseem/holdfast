// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! The lamp in the notification area.

use std::sync::Arc;
use std::time::Duration;

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Wry};

use crate::core::health::Level;
use crate::service::{PlanView, Service, Work};

const SIZE: u32 = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lamp {
    Lit,
    Unlit,
    Warning,
}

/// Lamp state and one plain sentence.
fn summary(plans: &[PlanView]) -> (Lamp, String) {
    let worst = plans.iter().filter(|p| !p.state.sample).max_by_key(|p| p.health.level);
    let Some(worst) = worst else { return (Lamp::Unlit, "No backups set up yet".into()) };
    let name = &worst.plan.name;
    match worst.health.level {
        Level::Good => (Lamp::Lit, "All backups are up to date".into()),
        Level::Waiting => (Lamp::Lit, format!("{name}: waiting for its drive")),
        Level::Attention => (Lamp::Unlit, format!("{name} needs a look")),
        Level::Trouble => (Lamp::Warning, format!("{name} is not protected")),
    }
}

/// Draws the lighthouse. Each pixel is sampled 16 times for smooth edges.
fn draw(lamp: Lamp) -> Image<'static> {
    let light: [f32; 3] = match lamp {
        Lamp::Lit => [255.0, 206.0, 92.0],
        Lamp::Unlit => [132.0, 146.0, 158.0],
        Lamp::Warning => [240.0, 104.0, 84.0],
    };
    let mut out = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let mut sum = [0.0f32; 4];
            for s in 0..16u32 {
                #[allow(clippy::cast_precision_loss)]
                let (px, py) = (x as f32 + (s % 4) as f32 * 0.25 + 0.125, y as f32 + (s / 4) as f32 * 0.25 + 0.125);
                let (dx, dy) = ((px - 16.0).abs(), py - 9.5);
                let corner = ((dx - 9.0).max(0.0)).hypot(((py - 16.0).abs() - 9.0).max(0.0));
                let colour = if dx.hypot(dy) < 6.0 {
                    Some(light)
                } else if (17.5..29.0).contains(&py) && dx < 3.4 + (py - 17.5) * 0.18 {
                    Some([236.0, 238.0, 236.0])
                } else if corner < 7.0 {
                    Some([31.0, 44.0, 56.0])
                } else {
                    None
                };
                if let Some(c) = colour {
                    for i in 0..3 {
                        sum[i] += c[i];
                    }
                    sum[3] += 1.0;
                }
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            for i in 0..4 {
                let v = if i == 3 { sum[3] / 16.0 * 255.0 } else { sum[i] / sum[3].max(1.0) };
                out.push(v.round() as u8);
            }
        }
    }
    Image::new_owned(out, SIZE, SIZE)
}

pub fn create(app: &AppHandle, svc: &Arc<Service>) -> tauri::Result<()> {
    let status = MenuItem::with_id(app, "status", "Starting", false, None::<&str>)?;
    let open = MenuItem::with_id(app, "open", "Open Holdfast", true, None::<&str>)?;
    let run = MenuItem::with_id(app, "run", "Back up everything now", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Holdfast", true, None::<&str>)?;
    let line = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&status, &line, &open, &run, &quit])?;
    let service = svc.clone();
    TrayIconBuilder::<Wry>::with_id("main")
        .icon(draw(Lamp::Unlit))
        .tooltip("Holdfast")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, e| match e.id.as_ref() {
            "open" => crate::show_window(app),
            "run" => run_all(&service),
            "quit" => quit_app(app, &service),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                crate::show_window(tray.app_handle());
            }
        })
        .build(app)?;

    let (handle, service) = (app.clone(), svc.clone());
    let refresh = move || {
        let Ok(plans) = service.views() else { return };
        let (lamp, text) = summary(&plans);
        let status = status.clone();
        let tray = handle.tray_by_id("main");
        // Menus may only be touched on the main thread.
        let _ = handle.run_on_main_thread(move || {
            let _ = status.set_text(&text);
            if let Some(t) = tray {
                let _ = t.set_tooltip(Some(format!("Holdfast. {text}")));
                let _ = t.set_icon(Some(draw(lamp)));
            }
        });
    };
    refresh();
    svc.on_change(Box::new(refresh));
    Ok(())
}

fn run_all(svc: &Arc<Service>) {
    for p in svc.views().unwrap_or_default() {
        if !p.state.sample
            && !p.plan.sources.is_empty()
            && let Err(f) = svc.submit(&p.plan.id, Work::Backup, "asked")
        {
            tracing::error!("couldn't start a backup from the tray: {f}");
        }
    }
}

/// Stops running work at a safe point first. An interrupted backup carries on
/// from what it already saved.
pub fn quit_app(app: &AppHandle, svc: &Arc<Service>) {
    svc.stop();
    let (app, svc) = (app.clone(), svc.clone());
    std::thread::spawn(move || {
        svc.wait_idle(Duration::from_secs(15));
        app.exit(0);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_lamps_look_different() {
        let at = |l| draw(l).rgba()[(9 * SIZE as usize + 16) * 4..][..4].to_vec();
        let (a, b, c) = (at(Lamp::Lit), at(Lamp::Unlit), at(Lamp::Warning));
        assert!(a != b && b != c && a != c);
        assert_eq!(a[3], 255);
        assert_eq!(draw(Lamp::Lit).rgba()[3], 0, "corners are clear");
    }

    #[test]
    fn nothing_set_up_is_not_reported_as_fine() {
        assert_eq!(summary(&[]).0, Lamp::Unlit);
    }
}
