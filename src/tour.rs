//! Guided tour: dims the window, highlights one part of the interface at a
//! time and explains it in a popover. Starts on first launch and can be
//! replayed from Settings.

use crate::app::View;
use crate::theme;
use egui::{Color32, Rect, RichText, Sense, Stroke, StrokeKind, pos2, vec2};
use std::collections::HashMap;

/// Parts of the interface a step can point at. Views register the rect of
/// each anchor every frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Anchor {
    SidebarMenu,
    SidebarWrite,
    SidebarLibrary,
    SidebarGrapher,
    SidebarGit,
    SidebarWhiteboard,
    SidebarCalendar,
    SidebarTheme,
    SidebarSettings,
    Files,
    Toolbar,
    Editor,
    Preview,
    AddPaper,
    PaperDetails,
    StatusBar,
}

pub type Anchors = HashMap<Anchor, Rect>;

pub struct Step {
    /// View to switch to for this step.
    pub view: Option<View>,
    pub anchor: Option<Anchor>,
    pub title: &'static str,
    pub body: &'static str,
}

pub const STEPS: &[Step] = &[
    Step {
        view: Some(View::Write),
        anchor: None,
        title: "Welcome to Spine",
        body: "A one-minute tour of where everything is. Use the arrow keys or the buttons below. You can replay it any time from Settings > Help.",
    },
    Step {
        view: Some(View::Write),
        anchor: Some(Anchor::SidebarMenu),
        title: "Menu",
        body: "New, open and recent projects, Save all, Import .bib, Export PDF and Close live here. {key:new-thesis} and {key:open-thesis} work everywhere.",
    },
    Step {
        view: Some(View::Write),
        anchor: Some(Anchor::SidebarWrite),
        title: "Write",
        body: "Your LaTeX editor with a live PDF preview ({key:view-write}). Click the icon again to hide the file list and get more room.",
    },
    Step {
        view: Some(View::Write),
        anchor: Some(Anchor::Files),
        title: "Your project at a glance",
        body: "Files, the outline of chapters and sections, and every TODO in your sources (% TODO … or \\todo{…}). Right-click a .tex file to make it the main file.",
    },
    Step {
        view: Some(View::Write),
        anchor: Some(Anchor::Toolbar),
        title: "Compile and cite",
        body: "Compile ({key:compile}) builds the PDF with the TeX installed on this computer, no internet needed. Cite ({key:insert-citation}) inserts a reference from your library.",
    },
    Step {
        view: Some(View::Write),
        anchor: Some(Anchor::Editor),
        title: "The editor",
        body: "Type \\cite{, \\ref{ or \\begin{ to get suggestions from your library and labels. {key:save} saves, and files also save themselves.",
    },
    Step {
        view: Some(View::Write),
        anchor: Some(Anchor::Preview),
        title: "PDF preview",
        body: "{key:show-in-pdf} shows the cursor's position in the PDF. Double-click anywhere in the PDF to jump to that line in the source, or double-click a line of the source to find it in the PDF.",
    },
    Step {
        view: Some(View::Library),
        anchor: Some(Anchor::SidebarLibrary),
        title: "Library",
        body: "Every paper you read, with its BibTeX entry, your notes and the PDF ({key:view-library}). references.bib is written from the library automatically.",
    },
    Step {
        view: Some(View::Library),
        anchor: Some(Anchor::AddPaper),
        title: "Add a paper",
        body: "A form asks for exactly the fields the BibTeX type needs, or you can paste a BibTeX entry. To just read a paper, use Add PDFs… or drop PDFs onto the window: they stay out of references.bib until you cite them.",
    },
    Step {
        view: Some(View::Library),
        anchor: Some(Anchor::PaperDetails),
        title: "Notes, ideas and the reader",
        body: "Keep a summary, ideas for your project, tags and reading status. Read PDF opens the paper with a highlighter, a pen and post-it notes.",
    },
    Step {
        view: Some(View::Grapher),
        anchor: Some(Anchor::SidebarGrapher),
        title: "Function grapher",
        body: "See what a function looks like: type y = … or x = …, pick colours, then copy it as a TikZ picture or insert it in your document ({key:view-grapher}).",
    },
    Step {
        view: Some(View::Git),
        anchor: Some(Anchor::SidebarGit),
        title: "Source control",
        body: "Save snapshots (commits) of your project, see exactly what changed, roll back to any earlier version and push to a remote as a backup ({key:view-git}).",
    },
    Step {
        view: Some(View::Whiteboard),
        anchor: Some(Anchor::SidebarWhiteboard),
        title: "Whiteboard",
        body: "Plan chapters and connect ideas with sticky notes, arrows, shapes and cards for papers from your library ({key:view-whiteboard}). Start one from your outline.",
    },
    Step {
        view: Some(View::Calendar),
        anchor: Some(Anchor::SidebarCalendar),
        title: "Calendar",
        body: "The days you work on the project make a streak. Turn the wheel to log how much you did today, and link Google or Apple Calendar to see your events here too ({key:view-calendar}).",
    },
    Step {
        view: Some(View::Calendar),
        anchor: Some(Anchor::SidebarTheme),
        title: "Light or dark",
        body: "Switch between light and dark here. You can also drag the tools' icons above into the order you like. More personalization is in Settings.",
    },
    Step {
        view: Some(View::Settings),
        anchor: Some(Anchor::SidebarSettings),
        title: "Settings",
        body: "Personalization, the editor, your project files and the compiler. Replay this tour from Settings > Help.",
    },
    Step {
        view: Some(View::Write),
        anchor: Some(Anchor::StatusBar),
        title: "Status line",
        body: "The last compile result, the number of citations and the word count of your project are always shown here.",
    },
    Step { view: Some(View::Write), anchor: None, title: "You're all set", body: "Happy writing! Everything works offline." },
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tour {
    pub step: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TourEvent {
    /// The step changed: switch to its view.
    Moved,
    Finished,
    Skipped,
}

impl Tour {
    pub fn current(&self) -> &'static Step {
        &STEPS[self.step.min(STEPS.len() - 1)]
    }
    pub fn is_first(&self) -> bool {
        self.step == 0
    }
    pub fn is_last(&self) -> bool {
        self.step + 1 >= STEPS.len()
    }
    pub fn next(&mut self) -> TourEvent {
        if self.is_last() {
            TourEvent::Finished
        } else {
            self.step += 1;
            TourEvent::Moved
        }
    }
    pub fn back(&mut self) -> Option<TourEvent> {
        if self.is_first() {
            None
        } else {
            self.step -= 1;
            Some(TourEvent::Moved)
        }
    }
}

/// Where to put a card of `size` next to `target` inside `screen`:
/// right, below, left or above, whichever fits first.
pub fn place_card(screen: Rect, target: Rect, size: egui::Vec2) -> Rect {
    let gap = 16.0;
    let clamp_y = |y: f32| y.clamp(screen.top() + 8.0, (screen.bottom() - size.y - 8.0).max(screen.top() + 8.0));
    let clamp_x = |x: f32| x.clamp(screen.left() + 8.0, (screen.right() - size.x - 8.0).max(screen.left() + 8.0));
    let min = if screen.right() - target.right() >= size.x + gap + 8.0 {
        pos2(target.right() + gap, clamp_y(target.center().y - size.y / 2.0))
    } else if screen.bottom() - target.bottom() >= size.y + gap + 8.0 {
        pos2(clamp_x(target.center().x - size.x / 2.0), target.bottom() + gap)
    } else if target.left() - screen.left() >= size.x + gap + 8.0 {
        pos2(target.left() - gap - size.x, clamp_y(target.center().y - size.y / 2.0))
    } else if target.top() - screen.top() >= size.y + gap + 8.0 {
        pos2(clamp_x(target.center().x - size.x / 2.0), target.top() - gap - size.y)
    } else {
        // Large targets (the editor): float inside, near the top.
        pos2(clamp_x(target.center().x - size.x / 2.0), clamp_y(target.top() + 40.0))
    };
    Rect::from_min_size(min, size)
}

/// Draw the overlay and the card; returns what the user did.
pub fn show(ctx: &egui::Context, tour: &mut Tour, anchors: &Anchors) -> Option<TourEvent> {
    // Keep typing out of the editor underneath.
    ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
    let screen = ctx.content_rect();
    let step = tour.current();
    let target = step.anchor.and_then(|a| anchors.get(&a)).map(|r| r.expand(5.0).intersect(screen));
    let dark = ctx.theme() == egui::Theme::Dark;
    let p = theme::palette(dark);

    // Dim everything except the target and swallow clicks.
    egui::Area::new(egui::Id::unique("tour-overlay")).order(egui::Order::Foreground).fixed_pos(screen.min).interactable(true).show(ctx, |ui| {
        let (_, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
        let dim = Color32::from_black_alpha(if dark { 150 } else { 105 });
        let painter = ui.painter();
        match target {
            Some(t) => {
                painter.rect_filled(Rect::from_min_max(screen.min, pos2(screen.right(), t.top())), 0.0, dim);
                painter.rect_filled(Rect::from_min_max(pos2(screen.left(), t.bottom()), screen.max), 0.0, dim);
                painter.rect_filled(Rect::from_min_max(pos2(screen.left(), t.top()), pos2(t.left(), t.bottom())), 0.0, dim);
                painter.rect_filled(Rect::from_min_max(pos2(t.right(), t.top()), pos2(screen.right(), t.bottom())), 0.0, dim);
                painter.rect_stroke(t, 8.0, Stroke::new(2.0, p.accent), StrokeKind::Outside);
            }
            None => {
                painter.rect_filled(screen, 0.0, dim);
            }
        }
    });

    let mut event = None;
    let size = vec2(340.0, 190.0);
    let card = match target {
        Some(t) => place_card(screen, t, size),
        None => Rect::from_center_size(screen.center(), size),
    };
    egui::Area::new(egui::Id::unique("tour-card")).order(egui::Order::Tooltip).fixed_pos(card.min).constrain(true).show(ctx, |ui| {
        egui::Frame::new()
            .fill(p.surface)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(12.0)
            .inner_margin(egui::Margin::same(18))
            .shadow(egui::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(if dark { 120 } else { 40 }) })
            .show(ui, |ui| {
                ui.set_width(size.x - 36.0);
                ui.label(RichText::new(format!("{} of {}", tour.step + 1, STEPS.len())).small().color(p.muted));
                ui.label(RichText::new(step.title).size(17.0).strong().color(p.text));
                ui.add_space(2.0);
                ui.label(RichText::new(crate::keymap::fill(ui.ctx(), step.body)).color(p.text));
                ui.add_space(12.0);
                // progress dots
                let (dots, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
                for i in 0..STEPS.len() {
                    let c = pos2(dots.left() + 4.0 + i as f32 * 12.0, dots.center().y);
                    let color = if i == tour.step { p.accent } else { p.border };
                    ui.painter().circle_filled(c, if i == tour.step { 3.5 } else { 3.0 }, color);
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if !tour.is_last() && ui.add(egui::Button::new(RichText::new("Skip tour").color(p.muted)).frame_when_inactive(false)).clicked() {
                        event = Some(TourEvent::Skipped);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let next_label = if tour.is_first() {
                            "Start tour"
                        } else if tour.is_last() {
                            "Finish"
                        } else {
                            "Next"
                        };
                        let next = ui.add(egui::Button::new(RichText::new(next_label).color(p.on_accent)).fill(p.accent).corner_radius(6.0));
                        if next.clicked() {
                            event = Some(tour.next());
                        }
                        if !tour.is_first() && event.is_none() && ui.button("Back").clicked() {
                            event = tour.back();
                        }
                    });
                });
            });
    });

    if event.is_none() {
        let (right, left, esc) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if right {
            event = Some(tour.next());
        } else if left {
            event = tour.back();
        } else if esc {
            event = Some(TourEvent::Skipped);
        }
    }
    event
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_well_formed() {
        assert!(STEPS.len() >= 8);
        assert!(STEPS.first().unwrap().anchor.is_none(), "starts with a welcome card");
        assert!(STEPS.last().unwrap().anchor.is_none(), "ends with a closing card");
        for s in STEPS {
            assert!(!s.title.is_empty() && s.body.len() > 20, "{}", s.title);
            assert!(s.body.len() < 260, "keep step text short: {}", s.title);
            assert!(s.view.is_some());
        }
        // every main area is covered
        for a in [Anchor::SidebarWrite, Anchor::SidebarLibrary, Anchor::SidebarGit, Anchor::SidebarWhiteboard, Anchor::SidebarSettings, Anchor::AddPaper, Anchor::Editor] {
            assert!(STEPS.iter().any(|s| s.anchor == Some(a)), "{a:?} not in the tour");
        }
    }

    #[test]
    fn navigation_stays_in_bounds() {
        let mut t = Tour::default();
        assert!(t.is_first());
        assert_eq!(t.back(), None);
        for _ in 1..STEPS.len() {
            assert_eq!(t.next(), TourEvent::Moved);
        }
        assert!(t.is_last());
        assert_eq!(t.next(), TourEvent::Finished);
        assert_eq!(t.step, STEPS.len() - 1);
        assert_eq!(t.back(), Some(TourEvent::Moved));
        assert_eq!(t.step, STEPS.len() - 2);
    }

    #[test]
    fn cards_are_placed_beside_targets_and_on_screen() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0));
        let size = vec2(340.0, 190.0);
        // sidebar button: card goes to its right
        let t = Rect::from_min_size(pos2(8.0, 10.0), vec2(40.0, 40.0));
        let c = place_card(screen, t, size);
        assert!(c.left() > t.right());
        assert!(screen.contains_rect(c));
        // right-hand preview: card goes to its left
        let t = Rect::from_min_max(pos2(1100.0, 0.0), pos2(1400.0, 900.0));
        let c = place_card(screen, t, size);
        assert!(c.right() < t.left() && screen.contains_rect(c));
        // status bar at the bottom: above it
        let t = Rect::from_min_max(pos2(0.0, 876.0), pos2(1400.0, 900.0));
        let c = place_card(screen, t, size);
        assert!(c.bottom() < t.top() && screen.contains_rect(c));
        // the whole editor: inside, still on screen
        let c = place_card(screen, screen.shrink(10.0), size);
        assert!(screen.contains_rect(c));
    }
}
