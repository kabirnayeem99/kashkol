//! The stack of screens: opening and closing them, and doing what they ask.

use std::io;
use std::time::Instant;

use super::network::Searched;
use super::{App, Layer};
use crate::canvas::Rect;
use crate::device::Device;
use crate::device::events::Message;
use crate::device::hardware::Report;
use crate::device::hardware::StorageFree;
use crate::device::refresh::Refresh;
use crate::screens::{Screen, ScreenRequest};

impl App {
    /// Puts a screen in front.
    pub(super) fn push(
        &mut self,
        screen: Box<dyn Screen>,
        device: &mut dyn Device,
        refresh: Refresh,
    ) -> io::Result<()> {
        let mut screen = screen;
        let area = screen.area(&self.metrics);
        let book = screen.book().is_some();
        let refresh = if book { Refresh::Full } else { refresh };
        self.drop_touches |= book;
        self.stack.push(Layer {
            screen,
            under: Vec::new(),
            covered: area.unwrap_or(Rect::new(0, 0, 0, 0)),
        });
        let Some(area) = area else {
            self.redraw(device, refresh)?;
            return Ok(());
        };
        // What is under it is on the canvas already.
        if let Some(top) = self.stack.last_mut() {
            top.under.clone_from(&self.canvas.pixels);
        }
        self.with_screen(|s, canvas, context| s.draw(canvas, context));
        // One that drew nothing would take every
        // touch unseen.
        if self
            .stack
            .last()
            .is_some_and(|top| top.under == self.canvas.pixels)
        {
            self.stack.pop();
            self.log.line("a screen drew nothing and was closed");
            return Ok(());
        }
        self.show_part(device, area, refresh)
    }

    /// Closes the screen in front.
    pub(super) fn pop(&mut self, device: &mut dyn Device) -> io::Result<()> {
        let Some(mut layer) = self.stack.pop() else {
            return Ok(());
        };
        layer.screen.save_now();
        let book_changed = self
            .stack
            .iter_mut()
            .rev()
            .find_map(|l| l.screen.book())
            .is_some_and(|b| b.take_changed());
        let overlay = layer.screen.area(&self.metrics).is_some();
        drop(layer.screen);
        if overlay && !book_changed && layer.under.len() == self.canvas.pixels.len() {
            // Put back, not drawn again.
            self.canvas.pixels = layer.under;
            self.show_part(device, layer.covered, Refresh::Partial)
        } else {
            self.redraw(device, Refresh::Partial)?;
            Ok(())
        }
    }

    /// Closes the screen in front and gives its tap to the one under it,
    /// showing only what that leads to.
    fn tap_under(&mut self, x: i32, y: i32, device: &mut dyn Device) -> io::Result<bool> {
        let Some(mut layer) = self.stack.pop() else {
            return Ok(false);
        };
        layer.screen.save_now();
        drop(layer.screen);
        let kept = layer.under.len() == self.canvas.pixels.len();
        if kept {
            self.canvas.pixels = layer.under;
        }
        match self.with_screen(|s, _, context| s.tap(x, y, context)) {
            ScreenRequest::Update(refresh) if kept => {
                self.fonts.start_screen();
                let mut areas = self.with_screen(|s, canvas, context| s.update(canvas, context));
                self.fonts.end_screen();
                areas.push(layer.covered);
                self.drawn(areas, refresh);
                Ok(false)
            }
            // A whole screen is drawn and shows the rest.
            request @ ScreenRequest::Push(_) => self.apply(request, device),
            _ => {
                self.redraw(device, Refresh::Partial)?;
                Ok(false)
            }
        }
    }

    /// Does what a screen asked for. True to end the app.
    pub(super) fn apply(
        &mut self,
        request: ScreenRequest,
        device: &mut dyn Device,
    ) -> io::Result<bool> {
        match request {
            ScreenRequest::Nothing => {}
            ScreenRequest::Exit => return Ok(true),
            // Drawn once the panel is free, so that of several quick taps
            // only where they end is drawn.
            ScreenRequest::Redraw(refresh @ (Refresh::Page | Refresh::Full)) => {
                let (before, since) = self.pending.unwrap_or((refresh, Instant::now()));
                let full = before == Refresh::Full || refresh == Refresh::Full;
                let refresh = if full { Refresh::Full } else { refresh };
                self.pending = Some((refresh, since));
            }
            ScreenRequest::Redraw(refresh) => {
                let refresh = self.pending.map_or(refresh, |p| p.0);
                self.redraw(device, refresh)?;
            }
            // Shown once no touch is waiting: of presses made while the panel
            // is busy only where they end is shown, all of it in one change.
            ScreenRequest::Update(refresh) => {
                self.fonts.start_screen();
                let areas = self.with_screen(|s, canvas, context| s.update(canvas, context));
                self.fonts.end_screen();
                self.drawn(areas, refresh);
            }
            ScreenRequest::Push(screen) => self.push(screen, device, Refresh::Partial)?,
            ScreenRequest::Replace(screen) => {
                if let Some(layer) = self.stack.pop()
                    && layer.under.len() == self.canvas.pixels.len()
                {
                    self.canvas.pixels = layer.under;
                }
                self.push(screen, device, Refresh::Partial)?;
            }
            ScreenRequest::Open(name) => return self.open_screen(name, device),
            ScreenRequest::Read(path) => self.read(&path, false, device)?,
            ScreenRequest::ReadAt(path, at) => {
                self.shared.sources.at = Some(at);
                let read = self.read(&path, false, device);
                self.shared.sources.at = None;
                read?;
            }
            ScreenRequest::ReadWhole(path) => {
                self.pause_screen();
                self.stack.clear();
                self.read(&path, true, device)?;
            }
            ScreenRequest::Back => self.pop(device)?,
            ScreenRequest::CloseAndTap(x, y) => return self.tap_under(x, y, device),
            ScreenRequest::Home => {
                self.pause_screen();
                self.stack.clear();
                self.redraw(device, Refresh::Partial)?;
            }
        }
        Ok(false)
    }

    /// Gives a result from another thread to the screens.
    pub(super) fn message(
        &mut self,
        message: &Message,
        device: &mut dyn Device,
    ) -> io::Result<bool> {
        // What the Kindle says is kept, whoever is there to hear it.
        let report = message.0.downcast_ref::<Report>();
        let wifi = self.shared.wifi;
        if let Some(report) = report {
            self.shared.note(report);
        }
        if let Some(found) = message.0.downcast_ref::<Searched>() {
            self.searched(found);
        }
        if let Some(free) = message.0.downcast_ref::<StorageFree>() {
            self.shared.storage_free = Some(free.0.clone());
        }
        let mut request = ScreenRequest::Nothing;
        for at in [None].into_iter().chain((0..self.stack.len()).map(Some)) {
            let answer = self.with_layer(at, |s, _, context| s.event(message.0.as_ref(), context));
            // Only the screen in front may change what is shown.
            if at == self.stack.len().checked_sub(1) {
                request = answer;
            } else if let (Some(at), ScreenRequest::Replace(screen)) = (at, answer) {
                // A book can finish opening under the quick panel. It takes
                // its place there, and shows once the panel closes.
                self.stack[at].screen = screen;
                if let Some(above) = self.stack.get_mut(at + 1) {
                    above.under.clear();
                }
            }
        }
        let exit = self.apply(request, device)?;
        if self.shared.wifi != wifi {
            self.show_wifi(device)?;
        }
        Ok(exit)
    }

    /// Writes what the screens must not lose.
    pub(super) fn pause_screen(&mut self) {
        for layer in &mut self.stack {
            layer.screen.save_now();
        }
    }
}
