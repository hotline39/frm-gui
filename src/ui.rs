use crate::parser::Status;
use gtk::{glib, prelude::*};
use std::{cell::Cell, rc::Rc, time::Duration};

#[derive(Default)]
pub struct Popup {
    view: Option<View>,
    hide: Rc<Cell<Option<glib::SourceId>>>,
}

impl Popup {
    pub fn update(&mut self, status: Option<&Status>) {
        if let Some(id) = self.hide.take() {
            id.remove();
        }
        let Some(status) = status else {
            if let Some(view) = &self.view {
                view.window.set_visible(false);
            }
            return;
        };
        // No display connection, theme setup or renderer until the first event.
        let view = self.view.get_or_insert_with(View::new);
        match status {
            Status::Download {
                game,
                file,
                percent,
            } => {
                view.game.set_label(game);
                view.value.set_label(&format!("{percent}%"));
                let action = if *percent == 100 {
                    "Complete"
                } else {
                    "Downloading"
                };
                view.detail.set_label(&format!("{action}  ·  {file}"));
                view.bar.set_visible(true);
                view.advance(*percent);
                if *percent == 100 {
                    let window = view.window.clone();
                    let pending = self.hide.clone();
                    self.hide.set(Some(glib::timeout_add_local_once(
                        Duration::from_millis(2500),
                        move || {
                            pending.take();
                            window.set_visible(false);
                        },
                    )));
                }
            }
            Status::Error { game, reason } => {
                view.game.set_label(game.as_deref().unwrap_or("FRM"));
                view.value.set_label("Failed");
                view.detail.set_label(reason);
                view.bar.set_visible(false);
            }
        }
        // Mapping without present() avoids requesting activation.
        view.window.set_visible(true);
    }
}

struct View {
    window: gtk::Window,
    game: gtk::Label,
    value: gtk::Label,
    bar: gtk::ProgressBar,
    detail: gtk::Label,
    target: Rc<Cell<Option<f64>>>,
}

impl View {
    fn new() -> Self {
        adw::init().expect("frm-gui needs a graphical session");
        let css = gtk::CssProvider::new();
        css.load_from_string(include_str!("style.css"));
        gtk::style_context_add_provider_for_display(
            &gtk::gdk::Display::default().unwrap(),
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let game = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["game"])
            .build();
        let value = gtk::Label::builder().css_classes(["value"]).build();
        let heading = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        heading.append(&game);
        heading.append(&value);
        let bar = gtk::ProgressBar::new();
        let detail = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .max_width_chars(42)
            .css_classes(["detail"])
            .build();
        let panel = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .css_classes(["panel"])
            .build();
        panel.append(&heading);
        panel.append(&bar);
        panel.append(&detail);
        let window = gtk::Window::builder()
            .title("frm-gui")
            .default_width(360)
            .decorated(false)
            .resizable(false)
            .focusable(false)
            .hide_on_close(true)
            .child(&panel)
            .build();
        let click = gtk::GestureClick::new();
        let weak = window.downgrade();
        click.connect_released(move |_, _, _, _| {
            if let Some(window) = weak.upgrade() {
                window.set_visible(false);
            }
        });
        window.add_controller(click);
        Self {
            window,
            game,
            value,
            bar,
            detail,
            target: Default::default(),
        }
    }

    fn advance(&self, percent: u8) {
        let to = f64::from(percent) / 100.0;
        let previous = self.target.replace(Some(to));
        if !self.window.is_visible() || to < previous.unwrap_or(self.bar.fraction()) {
            self.bar.set_fraction(to);
        }
        // A burst changes the destination without restarting the frame clock.
        if previous.is_some() {
            return;
        }
        if self.bar.fraction() == to {
            self.target.set(None);
            return;
        }
        let target = self.target.clone();
        let bar = self.bar.clone();
        glib::timeout_add_local(Duration::from_millis(30), move || {
            let to = target.get().unwrap();
            let gap = to - bar.fraction();
            if gap <= 0.004 {
                bar.set_fraction(to);
                target.set(None);
                glib::ControlFlow::Break
            } else {
                bar.set_fraction(to - gap * 0.32);
                glib::ControlFlow::Continue
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "needs a display"]
    fn popup_lifecycle() {
        glib::set_program_name(Some("frm-gui"));
        let mut popup = Popup::default();
        let download = |percent| Status::Download {
            game: "arcade".into(),
            file: "arcade.zip".into(),
            percent,
        };
        let wait = |ms| {
            let loop_ = glib::MainLoop::new(None, false);
            let timer = loop_.clone();
            glib::timeout_add_local_once(Duration::from_millis(ms), move || timer.quit());
            loop_.run();
        };
        popup.update(Some(&download(68)));
        wait(450);
        let view = popup.view.as_ref().unwrap();
        assert!(view.window.is_mapped());
        assert_eq!(view.value.text(), "68%");
        assert_eq!(view.bar.fraction(), 0.68);
        if let Some(path) = std::env::var_os("FRM_PREVIEW") {
            let paintable = gtk::WidgetPaintable::new(Some(&view.window));
            let snapshot = gtk::Snapshot::new();
            paintable.snapshot(
                &snapshot,
                f64::from(view.window.width()) * 2.0,
                f64::from(view.window.height()) * 2.0,
            );
            let node = snapshot.to_node().unwrap();
            view.window
                .renderer()
                .unwrap()
                .render_texture(&node, None)
                .save_to_png(path)
                .unwrap();
        }
        let window = view.window.clone();
        popup.update(Some(&download(100)));
        wait(500);
        assert_eq!(popup.view.as_ref().unwrap().bar.fraction(), 1.0);
        popup.update(Some(&download(4)));
        wait(2150);
        assert!(window.is_mapped());
        popup.update(Some(&download(100)));
        wait(2350);
        assert!(window.is_mapped());
        wait(300);
        assert!(!window.is_mapped());
        popup.update(Some(&Status::Error {
            game: None,
            reason: "Missing file [demo.json]".into(),
        }));
        wait(300);
        let view = popup.view.as_ref().unwrap();
        assert!(window.is_mapped());
        assert!(!view.bar.is_visible());
        assert_eq!(view.detail.text(), "Missing file [demo.json]");
        popup.update(None);
        assert!(!window.is_mapped());
    }
}
