//! Finding another city: the player types the name of any town, and the game makes a city out of what public
//! sources know about it ([`life_towers::live`]). That takes about a minute, on the side, while the game goes on.

use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy_egui::egui::{self, RichText};
use life_towers::city::CityData;
use life_towers::live::names::{Town, Towns};
use life_towers::live::{self, HOME};

use super::super::office::note;
use super::dock::{GREY, WARN};
use super::town::count;

/// Rows on the list of towns that fit.
const FIT: usize = 9;

/// Something that was looked for, and what came of it.
pub enum Done {
    Towns(Result<Arc<Towns>, String>),
    City(Result<&'static str, String>),
    /// Empty lots in a city that had no list of them.
    Lots(&'static str, Result<(), String>),
}

/// What the game is looking for on the side.
struct Work {
    /// What it is, such as "Boise, Idaho".
    what: String,
    /// What is being done for it right now.
    now: Arc<Mutex<String>>,
    since: Instant,
    done: Mutex<Receiver<Done>>,
}

#[derive(Default)]
pub struct Find {
    /// Shown in the place of the map.
    pub open: bool,
    words: String,
    /// Every town in the world, once the list is here.
    towns: Option<Arc<Towns>>,
    /// The words that were looked up last, and the towns that fit them.
    fit: (String, Vec<Town>),
    work: Option<Work>,
    /// What went wrong the last time, and why.
    trouble: Option<String>,
}

/// Does the game know this town already?
fn known(town: &Town) -> Option<&'static str> {
    let slug = town.slug();
    let made = |slug: &str| live::named(slug).filter(|f| f.about.town == town.id).map(|f| f.slug.as_str());
    CityData::all().iter().map(|c| c.0).find(|s| *s == slug).or_else(|| made(&slug)).or_else(|| made(&format!("{slug}-{}", town.id)))
}

impl Find {
    /// The open page with these words typed in. A picture is taken once, so it waits for the list of towns.
    pub fn with(words: &str, wait: bool) -> Find {
        let towns = wait.then(|| Towns::here(Path::new(HOME)).inspect_err(|e| eprintln!("{e}")).ok()).flatten();
        Find { open: true, words: words.to_owned(), towns: towns.map(Arc::new), ..Find::default() }
    }

    fn start(&mut self, ctx: &egui::Context, what: &str, first: &str, job: impl FnOnce(live::Say) -> Done + Send + 'static) {
        let (send, receive): (Sender<Done>, _) = channel();
        let now = Arc::new(Mutex::new(first.to_owned()));
        self.trouble = None;
        self.work = Some(Work { what: what.to_owned(), now: now.clone(), since: Instant::now(), done: receive.into() });
        // Tests do not go on the web.
        if cfg!(test) {
            return;
        }
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let done = job(&|text| {
                text.clone_into(&mut now.lock().unwrap());
                ctx.request_repaint();
            });
            // Nobody waits for it any more if the player began another game.
            let _ = send.send(done);
            ctx.request_repaint();
        });
    }

    fn towns(&mut self, ctx: &egui::Context) {
        self.start(ctx, "the list of towns", "Fetching the names of all towns. This happens only once.", |_| Done::Towns(Towns::here(Path::new(HOME)).map(Arc::new)));
    }

    fn city(&mut self, ctx: &egui::Context, town: &Town) {
        let town = town.clone();
        self.start(ctx, &town.full(), "Getting ready", move |say| Done::City(live::find(Path::new(HOME), &town, say)));
    }

    /// Look for the empty lots in a city that has no list of them.
    pub fn lots(&mut self, ctx: &egui::Context, slug: &'static str, name: &str) {
        self.open = true;
        let name = name.to_owned();
        self.start(ctx, &format!("Empty lots in {name}"), "Getting ready", move |say| {
            let look = || {
                let towns = Towns::here(Path::new(HOME))?;
                let town = towns.look_up(&name, 1).first().map(|t| (*t).clone()).ok_or("it is not on the list of towns")?;
                live::find_lots(Path::new(HOME), slug, &town, say)
            };
            Done::Lots(slug, look())
        });
    }

    /// What is being looked for, if anything is.
    pub fn busy(&self) -> Option<&str> {
        self.work.as_ref().map(|w| w.what.as_str())
    }

    /// What has come of it since the last look.
    pub fn look(&mut self, ctx: &egui::Context) -> Option<Done> {
        let work = self.work.as_ref()?;
        let done = match work.done.lock().unwrap().try_recv() {
            Err(TryRecvError::Empty) => {
                // The seconds go on.
                ctx.request_repaint_after(Duration::from_millis(500));
                return None;
            }
            // Only if the game itself went wrong on the way.
            Err(TryRecvError::Disconnected) if !cfg!(test) => Done::City(Err("the search broke off".into())),
            Err(TryRecvError::Disconnected) => return None,
            Ok(done) => done,
        };
        let what = self.work.take().map(|w| w.what).unwrap_or_default();
        match &done {
            Done::Towns(Ok(all)) => self.towns = Some(all.clone()),
            Done::City(Ok(_)) | Done::Lots(_, Ok(())) => (self.open, self.words) = (false, String::new()),
            Done::Towns(Err(e)) | Done::City(Err(e)) | Done::Lots(_, Err(e)) => {
                eprintln!("{what}: {e}");
                // An address means that somebody did not answer.
                let why = if e.contains("://") { "Check that you are online, and try again in a while.".to_owned() } else { format!("The reason: {e}.") };
                self.trouble = Some(format!("This did not work: {what}. {why}"));
            }
        }
        Some(done)
    }

    /// The page. Returns the city to look at if the player picks one that is known.
    pub fn draw(&mut self, ui: &mut egui::Ui) -> Option<&'static str> {
        let mut go = None;
        ui.label("Type the name of any town in the world. The game makes a city out of what is known about its people, roads and land.");
        ui.add_space(6.0);
        if let Some(w) = &self.work {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.strong(&w.what);
            });
            ui.label(w.now.lock().unwrap().as_str());
            note(ui, format!("{} seconds so far. Most towns take less than a minute. You can close this and play on.", w.since.elapsed().as_secs()));
            return None;
        }
        if let Some(trouble) = &self.trouble {
            ui.label(RichText::new(trouble).color(WARN));
        }
        let Some(towns) = self.towns.clone() else {
            // Not again and again when it fails.
            if self.trouble.is_none() || ui.button("Try again").clicked() {
                self.towns(&ui.ctx().clone());
            }
            return None;
        };
        let typed = ui.add(egui::TextEdit::singleline(&mut self.words).hint_text("Such as Boise, Idaho").desired_width(380.0));
        typed.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Name of the town"));
        if self.words.is_empty() && !typed.lost_focus() {
            typed.request_focus();
        }
        if self.words != self.fit.0 {
            self.fit = (self.words.clone(), towns.look_up(&self.words, FIT).into_iter().cloned().collect());
        }
        ui.add_space(4.0);
        let mut find = None;
        egui::Grid::new("towns").num_columns(4).spacing([22.0, 8.0]).show(ui, |ui| {
            for town in &self.fit.1 {
                ui.strong(&town.name);
                let state = [&town.region[1], &town.country[1]].into_iter().filter(|p| !p.is_empty()).map(String::as_str).collect::<Vec<_>>().join(", ");
                ui.label(state);
                ui.label(RichText::new(format!("{} people", count(town.people as f64))).color(GREY));
                match known(town) {
                    Some(slug) if ui.button("Go there").clicked() => go = Some(slug),
                    None if ui.button("Make this city").clicked() => find = Some(town.clone()),
                    _ => {}
                }
                ui.end_row();
            }
        });
        if self.fit.1.is_empty() && !self.words.trim().is_empty() {
            ui.label("No town by that name. Try it with fewer letters, or as people there write it.");
        }
        ui.add_space(8.0);
        note(ui, "It asks public sources, such as a census, land records and maps of the world. They learn which town is wanted, and nothing about you.");
        note(ui, "What it finds stays on your computer. Newer data never changes a city that is there.");
        if let Some(town) = find {
            self.city(&ui.ctx().clone(), &town);
        }
        if go.is_some() {
            (self.open, self.words) = (false, String::new());
        }
        go
    }
}

/// What a city that was found is made from, and how sure each part is. It is open where there is room for it.
pub fn sources(ui: &mut egui::Ui, found: &live::Found, room: bool) {
    egui::CollapsingHeader::new("What this city is made from").id_salt(("sources", room)).default_open(room).show(ui, |ui| {
        for s in &found.about.from {
            let (sure, color) = match s.sure {
                live::Sure::Counted => ("counted", super::dock::GREEN),
                live::Sure::Mapped => ("from a map", GREY),
                live::Sure::Guess => ("a guess", WARN),
            };
            ui.horizontal_wrapped(|ui| {
                ui.strong(&s.what);
                ui.label(RichText::new(sure).color(color).small());
            });
            note(ui, s.from.as_str());
        }
        note(ui, format!("Made on {}. It stays as it was on that day.", found.about.made));
    });
}

#[cfg(test)]
impl Find {
    pub fn type_in(&mut self, words: &str) {
        words.clone_into(&mut self.words);
    }

    /// Answer in the place of the web.
    pub fn answer(&mut self, done: Done) {
        let (send, receive) = channel();
        send.send(done).unwrap_or_else(|_| panic!("somebody listens"));
        self.work.as_mut().expect("something is being looked for").done = receive.into();
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;
    use life_towers::live::names::readable;

    use super::super::{Options, Real};
    use super::*;

    /// A name with other letters would be a row of boxes.
    #[test]
    fn the_fonts_have_every_letter_that_a_name_may_have() {
        let mut h = Harness::builder().build_ui_state(|ui, real: &mut Real| real.draw(ui), Real::new(Options { seed: Some(5), ..Default::default() }));
        h.run_steps(3);
        let missing: String = h.ctx.fonts_mut(|f| (' '..='\u{ffff}').filter(|c| !c.is_control() && readable(&c.to_string()) && !f.has_glyph(&egui::FontId::proportional(16.0), *c)).collect());
        assert!(missing.is_empty(), "{:x?}", missing.chars().map(u32::from).collect::<Vec<_>>());
    }
}
