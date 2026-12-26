//! Saved games: a folder for each in `saves/`, written while the player plays, and the screen that
//! lists them. What is in the file is up to [`life_towers::site::saved`].

use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevy_egui::egui;
use life_towers::live;
use life_towers::site::around;
use life_towers::site::saved::{self, Card, Game};
use life_towers::site::venture::Account;
use life_towers::site::{Holding, Stage, Village};

use super::projects::stage_name;
use super::scene::Land;
use super::{Eye, Options, Real};

/// In the game's folder.
pub const HOME: &str = "saves";
const FILE: &str = "game.json.gz";
/// How long the game waits before it writes again, while the clock runs and while it stands still.
const PAUSES: [Duration; 2] = [Duration::from_secs(10), Duration::from_secs(1)];

/// The land around a lot, to be kept with the game: city, lot and map.
pub type Around = (String, String, Arc<Land>);

/// A game on its way to the disk, and what lies beside it.
struct Packed {
    folder: PathBuf,
    text: Vec<u8>,
    lands: Vec<Around>,
    /// The cities in it that did not come with the program.
    cities: Vec<&'static str>,
}

/// A game on the list.
pub struct Entry {
    pub id: String,
    pub card: Result<Card, String>,
}

#[derive(Default)]
pub struct Saves {
    /// Where games are kept. Nowhere in tests, in pictures and on a tour.
    pub home: Option<PathBuf>,
    /// The folder of the game in progress, once it has one.
    id: Option<String>,
    /// Something has happened since the game was last written.
    pub news: bool,
    /// The day on the clock when that was looked at last.
    day: u64,
    last: Option<Instant>,
    /// What was written last, so that nothing is written twice.
    written: Option<u64>,
    work: Option<JoinHandle<Result<(), String>>>,
    /// Why the last attempt failed.
    pub trouble: Option<String>,
    /// The games there are, newest first, and the first one on screen.
    list: Option<Vec<Entry>>,
    pub first: usize,
}

/// Put a finished file in the place of the old one. On Windows that has to wait while something else is
/// looking at the old one, such as a virus scanner, which seldom takes long.
fn replace(part: &Path, file: &Path) -> std::io::Result<()> {
    for _ in 0..20 {
        if fs::rename(part, file).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    fs::rename(part, file)
}

/// Everything goes under another name first, so that a game is never half written. A game that could
/// not be opened again does not take the place of one that can.
fn put_away(Packed { folder, text, lands, cities }: &Packed) -> Result<(), String> {
    let put = |zipped: &[u8]| -> std::io::Result<()> {
        fs::create_dir_all(folder)?;
        for city in cities {
            live::copy(city, folder)?;
        }
        for (city, lot, land) in lands {
            around::copy(folder, city, lot, &land.map)?;
        }
        let part = folder.join("game.part");
        let mut file = File::create(&part)?;
        file.write_all(zipped)?;
        file.sync_all()?;
        drop(file);
        replace(&part, &folder.join(FILE))
    };
    let zipped = saved::zip(text).map_err(|e| e.to_string())?;
    saved::read(&zipped[..]).map_err(|e| format!("it would not open again. {e}"))?;
    put(&zipped).map_err(|e| e.to_string())
}

impl Saves {
    /// The folder of the game in progress.
    pub fn folder(&self) -> Option<PathBuf> {
        Some(self.home.as_ref()?.join(self.id.as_ref()?))
    }

    /// The next thing written is a game of its own.
    pub fn new_game(&mut self) {
        self.wait();
        (self.id, self.written, self.last, self.trouble) = (None, None, None, None);
        self.news = true;
    }

    /// Hear how the writing went, if it is done.
    fn wait(&mut self) {
        if let Some(work) = self.work.take() {
            self.done(work.join().unwrap_or_else(|_| Err("the game could not write the file".into())));
        }
    }

    fn done(&mut self, how: Result<(), String>) {
        self.trouble = how.err();
        if let Some(e) = &self.trouble {
            eprintln!("The game could not be saved: {e}");
            // Try again at the next chance.
            (self.written, self.news) = (None, true);
        }
        self.list = None;
    }

    /// Is the game in progress safe on the disk?
    pub fn safe(&self) -> bool {
        self.id.is_some() && self.trouble.is_none()
    }

    /// Is this the game in progress?
    pub fn is_current(&self, id: &str) -> bool {
        self.id.as_deref() == Some(id)
    }

    /// The games that can be found, newest first.
    pub fn list(&mut self) -> &[Entry] {
        let home = self.home.as_deref();
        self.list.get_or_insert_with(|| {
            let folders = home.and_then(|h| fs::read_dir(h).ok()).into_iter().flatten().flatten();
            let mut all: Vec<(SystemTime, Entry)> = folders
                .filter_map(|f| {
                    let file = f.path().join(FILE);
                    let when = fs::metadata(&file).ok()?.modified().unwrap_or(UNIX_EPOCH);
                    let card = File::open(file).map_err(|e| e.to_string()).and_then(saved::card);
                    Some((when, Entry { id: f.file_name().into_string().ok()?, card }))
                })
                .collect();
            all.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.id.cmp(&a.1.id)));
            all.into_iter().map(|a| a.1).collect()
        })
    }

    /// The last game that was played, as it is on the list.
    pub fn latest(&mut self) -> Option<(String, Card)> {
        self.list().iter().find_map(|e| Some((e.id.clone(), e.card.as_ref().ok()?.clone())))
    }

    fn read(&self, folder: &Path) -> Result<Game, String> {
        live::look_in(folder);
        saved::read(File::open(folder.join(FILE)).map_err(|e| e.to_string())?)
    }
}

fn card(company: &str, holding: &Holding, here: &Village) -> Card {
    let v = &here.venture;
    let (bank, trouble) = match v.trouble {
        Some(t) if v.stage < Stage::Sold => (format!("Takes over in {} days", t.until.saturating_sub(v.day)), true),
        _ if v.stage == Stage::Lost => ("Took the project".into(), true),
        _ if v.debt() > 0 => ("Paid on time".into(), false),
        _ => (if v.stage < Stage::Building { "No loan yet" } else { "No loan" }.into(), false),
    };
    Card {
        company: company.trim().to_owned(),
        place: v.site.name.clone(),
        projects: holding.projects(here).len() as u32,
        date: v.date().to_string(),
        stage: stage_name(v, v.stage).to_owned(),
        open: v.opened.is_some(),
        building: matches!(v.stage, Stage::Clearing | Stage::Building),
        homes: v.site.shops.most == 0,
        cash: v.balance(Account::Holding),
        economy: here.world.cycle.phase.name().to_owned(),
        bank,
        trouble,
    }
}

impl Real {
    /// The game as text, if it has changed since it was last written.
    fn pack(&mut self) -> Option<Packed> {
        self.saves.news = false;
        self.saves.last = Some(Instant::now());
        let text = saved::write(&card(&self.settings.company, &self.holding, &self.village), self.plan, &self.holding, &self.village);
        let lands = self.maps.found();
        let mut hash = DefaultHasher::new();
        (&text, lands.len()).hash(&mut hash);
        let hash = Some(hash.finish());
        if self.saves.written == hash {
            return None;
        }
        self.saves.written = hash;
        let home = self.saves.home.as_ref()?;
        let id = self.saves.id.get_or_insert_with(|| {
            let mut n = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |t| t.as_millis());
            while home.join(n.to_string()).exists() {
                n += 1;
            }
            n.to_string()
        });
        let cities = live::all().into_iter().map(|c| c.0).filter(|c| self.holding.city_named(c).is_some()).collect();
        Some(Packed { folder: home.join(id), text, lands, cities })
    }

    fn can_save(&self) -> bool {
        self.saves.home.is_some() && self.shot.is_none() && self.menus.is_playing() && self.tour.is_none()
    }

    /// Write the game now and then, on the side. After every click or key there may be something new.
    pub fn save_along(&mut self, ctx: &egui::Context) {
        if !self.can_save() {
            return;
        }
        let day = self.village.world.tick;
        let touched = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::PointerButton { .. } | egui::Event::Key { .. })));
        self.saves.news |= touched || std::mem::replace(&mut self.saves.day, day) != day;
        if self.saves.work.as_ref().is_some_and(|w| w.is_finished()) {
            self.saves.wait();
        }
        let pause = PAUSES[if self.running { 0 } else { 1 }];
        if !self.saves.news || self.saves.work.is_some() || self.saves.last.is_some_and(|t| t.elapsed() < pause) {
            return;
        }
        if let Some(game) = self.pack() {
            self.saves.work = Some(std::thread::spawn(move || put_away(&game)));
        }
    }

    /// Write the game at once, before it is left. True if it is safe.
    pub fn save_now(&mut self) -> bool {
        if !self.can_save() {
            return false;
        }
        self.saves.wait();
        if let Some(game) = self.pack() {
            self.saves.done(put_away(&game));
        }
        self.saves.safe()
    }

    /// Go on with a saved game.
    pub fn open_game(&mut self, id: &str) -> Result<(), String> {
        self.save_now();
        let folder = self.saves.home.as_ref().ok_or("There are no saved games here.")?.join(id);
        let Game { draft, holding, here } = self.saves.read(&folder)?;
        let company = self.saves.list().iter().find(|e| e.id == id).and_then(|e| Some(e.card.as_ref().ok()?.company.clone()));
        self.start_from(Real::new(Options { seed: Some(holding.seed()), ..Default::default() }));
        // Its own cities stay as they were, whatever has been found since.
        live::look_in(&folder);
        (self.holding, self.village) = (holding, here);
        self.settings.company = company.unwrap_or_default();
        self.settings.save();
        self.saves.new_game();
        (self.saves.id, self.saves.news, self.saves.day) = (Some(id.to_owned()), false, self.village.world.tick);
        self.maps.kept = self.saves.folder();
        self.known.clear();
        self.arrive();
        self.plan = draft;
        self.goal = Eye::over(self.site);
        self.eye = self.goal;
        Ok(())
    }

    /// Throw a saved game away. If it is the one in progress, that ends too.
    pub fn delete_game(&mut self, id: &str) {
        self.saves.wait();
        let Some(home) = &self.saves.home else { return };
        if let Err(e) = fs::remove_dir_all(home.join(id)) {
            eprintln!("The saved game could not be deleted: {e}");
        }
        self.saves.list = None;
        if self.saves.is_current(id) {
            self.saves.new_game();
            self.menus.stop_playing();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::made_up;
    use super::super::{Page, save_at_the_end};
    use super::*;
    use bevy::prelude::{App, Entity, MinimalPlugins, ResMut, Update, Window, WindowPlugin, With};
    use bevy::window::WindowCloseRequested;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use life_towers::city::{CityData, LotUse};
    use life_towers::site::Plan;

    /// A folder for one test, gone when the test is over.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let f = std::env::temp_dir().join(format!("life-towers-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&f);
            Folder(f)
        }

        fn game(&self, options: Options) -> Harness<'static, Real> {
            let mut real = Real::new(options);
            real.saves.home = Some(self.0.clone());
            let mut h = Harness::builder().with_size([1560.0, 960.0]).build_ui_state(|ui, real: &mut Real| real.draw(ui), real);
            h.run_steps(3);
            h
        }

        fn title(&self) -> Harness<'static, Real> {
            self.game(Options { seed: Some(4), page: Some(Page::Title), ..Default::default() })
        }

        fn count(&self) -> usize {
            fs::read_dir(&self.0).map_or(0, |d| d.count())
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn press(h: &mut Harness<'static, Real>, label: &str) {
        h.get_by_label(label).click();
        h.run_steps(3);
    }

    /// Everything about a game that has to come back.
    fn whole(real: &Real) -> Vec<u8> {
        saved::write(&card("", &real.holding, &real.village), real.plan, &real.holding, &real.village)
    }

    #[test]
    fn a_game_goes_on_after_the_program_has_been_closed() {
        let folder = Folder::new("goes-on");
        let mut h = folder.game(Options { seed: Some(5), until: Some("building".into()), ..Default::default() });
        h.state_mut().settings.company = "Oak & Sons".into();
        press(&mut h, "Menu");
        press(&mut h, "Leave to the title screen");
        press(&mut h, "Quit");
        assert!(h.state().menus.wants_to_quit(), "nothing is lost, so nobody asks twice");
        let before = whole(h.state());
        drop(h);

        let mut h = folder.title();
        press(&mut h, "Continue");
        assert!(h.state().menus.page.is_none() && !h.state().running);
        assert_eq!(h.state().settings.company, "Oak & Sons");
        assert!(whole(h.state()) == before);
        // It stays the same game, and is not written to a second place.
        h.state_mut().step_once();
        assert!(h.state_mut().save_now());
        assert_eq!(folder.count(), 1);
    }

    /// Whoever looks after a place comes back too, and so does what the player has heard.
    #[test]
    fn a_game_that_started_small_goes_on_and_nothing_is_told_twice() {
        let folder = Folder::new("small");
        let mut h = folder.game(Options { seed: Some(5), small: true, until: Some("open".into()), ..Default::default() });
        let real = h.state_mut();
        real.village.hire(Some(1)).unwrap();
        real.village.venture.partners.trust = [70.0; 5];
        real.step_once();
        let heard = (real.asked, real.known.clone());
        assert!(real.asked < real.site.player.share && real.known.len() == 1, "the school is within reach");
        assert!(real.save_now());
        let before = whole(real);
        drop(h);

        let mut h = folder.title();
        press(&mut h, "Continue");
        let real = h.state_mut();
        assert!(whole(real) == before);
        assert_eq!((real.site.id.as_str(), real.village.venture.manager), ("corner-lot", Some(1)));
        assert_eq!((real.asked, real.known.clone()), heard);
        real.running = true;
        real.step_once();
        assert!(real.running, "{}", real.status);
    }

    #[test]
    fn the_game_is_written_along_the_way_without_being_asked() {
        let folder = Folder::new("along");
        let mut h = folder.game(Options { seed: Some(5), ..Default::default() });
        assert_eq!(folder.count(), 0, "nothing has happened yet");
        h.state_mut().step_once();
        h.run_steps(2);
        h.state_mut().saves.wait();
        assert_eq!(h.state_mut().saves.list().len(), 1);
        let first = h.state_mut().saves.latest().unwrap().1.date;
        h.state_mut().step_once();
        h.state_mut().saves.last = None;
        h.run_steps(2);
        h.state_mut().saves.wait();
        assert_ne!(h.state_mut().saves.latest().unwrap().1.date, first);
    }

    #[test]
    fn closing_the_window_loses_nothing() {
        let folder = Folder::new("closed");
        let mut real = Real::new(Options { seed: Some(5), ..Default::default() });
        real.saves.home = Some(folder.0.clone());
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, WindowPlugin::default())).insert_resource(real);
        app.add_systems(Update, |mut real: ResMut<Real>| real.step_once());
        save_at_the_end(&mut app);
        app.update();
        let window = app.world_mut().query_filtered::<Entity, With<Window>>().single(app.world()).unwrap();
        app.world_mut().write_message(WindowCloseRequested { window });
        for _ in 0..5 {
            if app.should_exit().is_none() {
                app.update();
            }
        }
        assert!(app.should_exit().is_some());
        let real = app.world().resource::<Real>();
        let kept = real.saves.read(&real.saves.folder().expect("it was saved")).unwrap();
        assert_eq!(kept.here.world.tick, real.village.world.tick);
    }

    #[test]
    fn a_file_that_is_in_use_for_a_moment_is_written_all_the_same() {
        let folder = Folder::new("in-use");
        let real = Real::new(Options { seed: Some(5), ..Default::default() });
        // A folder with that name cannot be replaced either, on any system.
        let taken = folder.0.join(FILE);
        fs::create_dir_all(&taken).unwrap();
        let other = std::thread::spawn({
            let taken = taken.clone();
            move || {
                std::thread::sleep(Duration::from_millis(400));
                fs::remove_dir(taken).unwrap();
            }
        });
        put_away(&Packed { folder: folder.0.clone(), text: whole(&real), lands: Vec::new(), cities: Vec::new() }).unwrap();
        other.join().unwrap();
        assert!(taken.is_file());
        assert_eq!(folder.count(), 1, "nothing is left over");
    }

    /// A saved game can be taken to another computer, where nobody has found its city.
    #[test]
    fn a_city_that_was_found_goes_along_with_the_game() {
        let (home, folder, slug) = (Folder::new("cities"), Folder::new("with-city"), "oakfield-saved");
        fs::create_dir_all(home.0.join(slug)).unwrap();
        for file in ["about.json", "city.json", "prices.toml", "lots.csv"] {
            fs::copy(Path::new("tests/found/oakfield-xx").join(file), home.0.join(slug).join(file)).unwrap();
        }
        live::look_in(&home.0);
        let mut h = folder.game(Options { seed: Some(5), ..Default::default() });
        let real = h.state_mut();
        let data = CityData::named(slug).unwrap();
        real.holding.open(&real.village, slug, || data.lots(&home.0.join(slug).join("lots.csv")).unwrap());
        let lot = real.holding.city_named(slug).unwrap().lots[0].clone();
        let site = real.holding.on_lot_in(slug, &real.village, &lot).unwrap();
        let rent = site.shops.rent;
        real.buy(site);
        assert!(real.save_now());
        let before = whole(real);
        drop(h);
        let id = fs::read_dir(&folder.0).unwrap().next().unwrap().unwrap().path();
        assert!(id.join(slug).join("about.json").exists());

        // The town has been found again, and shops are dearer there now.
        let prices = home.0.join(slug).join("prices.toml");
        fs::write(&prices, fs::read_to_string(&prices).unwrap().replace("rent = 24.5", "rent = 60.0")).unwrap();
        let about = home.0.join(slug).join("about.json");
        fs::write(&about, fs::read_to_string(&about).unwrap().replace("2026-12-25", "2031-01-01")).unwrap();
        live::look_in(&home.0);
        let mut h = folder.title();
        press(&mut h, "Continue");
        let real = h.state_mut();
        assert!(whole(real) == before);
        assert_eq!((real.site.city.as_str(), live::named(slug).unwrap().about.made.as_str()), (slug, "2026-12-25"));
        // Another lot there still costs what it did.
        let lots = &real.holding.city_named(slug).unwrap().lots;
        let next = lots.iter().find(|l| l.taken.is_none() && l.used_for == lot.used_for && l.zone == lot.zone).or(lots.iter().find(|l| l.taken.is_none() && l.used_for == lot.used_for)).unwrap();
        let there = real.holding.on_lot_in(slug, &real.village, next).unwrap().shops.rent;
        assert!((there / rent - 1.0).abs() < 0.4, "{there} next to {rent}");
        // Whoever deletes the game while playing it, or the city, still has both when it is saved again.
        fs::remove_dir_all(&id).unwrap();
        fs::remove_dir_all(home.0.join(slug)).unwrap();
        real.step_once();
        assert!(real.save_now());
        let again = fs::read_dir(&folder.0).unwrap().next().unwrap().unwrap().path();
        assert!(again.join(slug).join("about.json").exists());
    }

    #[test]
    fn a_new_game_leaves_the_old_one_alone_and_each_can_be_deleted() {
        let folder = Folder::new("two");
        let mut h = folder.title();
        for keep in ["Start with a clear site", "Start with the old school"] {
            for label in ["New game", "Build here", "Big: the old school", "Next: the plan", keep] {
                press(&mut h, label);
            }
            press(&mut h, "Menu");
            press(&mut h, "Leave to the title screen");
        }
        press(&mut h, "Saved games");
        assert_eq!((folder.count(), h.state_mut().saves.list().len()), (2, 2));
        press(&mut h, "Continue 2");
        assert!(!h.state().village.venture.plan.keep_school, "the older game");
        press(&mut h, "Menu");
        press(&mut h, "Leave to the title screen");
        press(&mut h, "Saved games");
        // The one just played is on top now if anything in it changed; either way both are there.
        let playing = h.state().saves.id.clone().unwrap();
        let at = h.state_mut().saves.list().iter().position(|e| e.id == playing).unwrap() + 1;
        press(&mut h, &format!("Delete {at}"));
        assert_eq!(folder.count(), 2, "it asks first");
        press(&mut h, &format!("Delete {at}"));
        assert_eq!(folder.count(), 1);
        press(&mut h, "Back");
        press(&mut h, "Continue");
        assert!(h.state().village.venture.plan.keep_school, "the game that is left");
    }

    #[test]
    fn a_file_that_cannot_be_read_says_so_and_the_others_still_open() {
        let folder = Folder::new("broken");
        let mut h = folder.game(Options { seed: Some(5), ..Default::default() });
        h.state_mut().step_once();
        assert!(h.state_mut().save_now());
        fs::create_dir_all(folder.0.join("9")).unwrap();
        fs::write(folder.0.join("9").join(FILE), "not a game").unwrap();
        drop(h);
        let mut h = folder.title();
        press(&mut h, "Saved games");
        assert_eq!(h.state_mut().saves.list().len(), 2);
        assert!(h.state_mut().saves.list()[0].card.is_err());
        h.get_by_label("Delete 1");
        assert!(h.query_by_label("Continue 1").is_none());
        press(&mut h, "Continue 2");
        assert_eq!(h.state().village.world.tick, 1);
    }

    #[test]
    fn continue_leads_to_the_list_if_the_last_game_does_not_open() {
        let folder = Folder::new("half");
        let mut h = folder.game(Options { seed: Some(5), ..Default::default() });
        h.state_mut().step_once();
        assert!(h.state_mut().save_now());
        // The part for the list is fine, and the game itself is not.
        let text = whole(h.state());
        let list = text.iter().position(|&b| b == b'\n').unwrap();
        let file = h.state().saves.folder().unwrap().join(FILE);
        fs::write(file, saved::zip(&[&text[..=list], b"{}"].concat()).unwrap()).unwrap();
        drop(h);
        let mut h = folder.title();
        press(&mut h, "Continue");
        assert_eq!(h.state().menus.page, Some(Page::Saved));
        assert!(!h.state().menus.is_playing());
        // Nothing was in progress, so nothing can be lost by trying again.
        press(&mut h, "Continue 1");
        assert_eq!(h.state().menus.page, Some(Page::Saved));
    }

    #[test]
    fn the_list_leads_back_to_the_game_in_progress() {
        let folder = Folder::new("back");
        let mut h = folder.game(Options { seed: Some(5), ..Default::default() });
        h.state_mut().step_once();
        h.state_mut().goal.far = 900.0;
        for label in ["Menu", "Leave to the title screen", "Saved games", "Continue 1"] {
            press(&mut h, label);
        }
        assert!(h.state().menus.page.is_none());
        assert_eq!(h.state().goal.far, 900.0, "as it was left, and not read again");
    }

    #[test]
    fn a_game_that_cannot_be_saved_is_not_lost_by_opening_another() {
        let folder = Folder::new("another");
        let mut h = folder.game(Options { seed: Some(5), ..Default::default() });
        h.state_mut().step_once();
        h.state_mut().begin(6, Some(Plan::default()));
        // A file stands where the folder of the second game should be.
        fs::write(folder.0.join("taken"), "in the way").unwrap();
        h.state_mut().saves.id = Some("taken".into());
        h.state_mut().step_once();
        h.state_mut().go_to(Page::Saved);
        h.run_steps(3);
        press(&mut h, "Continue 1");
        assert!(h.state().seed == 6 && h.state().menus.page == Some(Page::Saved), "it asks first");
        press(&mut h, "Continue 1");
        assert!(h.state().seed == 5 && h.state().menus.page.is_none());
        assert!(h.state().saves.safe(), "this one is fine");
    }

    #[test]
    fn a_game_that_cannot_be_saved_is_not_lost_by_one_wrong_click() {
        let folder = Folder::new("full");
        // A file stands where the folder should be.
        fs::write(&folder.0, "in the way").unwrap();
        let mut h = folder.game(Options { seed: Some(5), page: Some(Page::Paused), ..Default::default() });
        h.state_mut().step_once();
        press(&mut h, "Leave to the title screen");
        press(&mut h, "Quit");
        assert!(h.state().saves.trouble.is_some() && !h.state().menus.wants_to_quit());
        press(&mut h, "Quit");
        assert!(h.state().menus.wants_to_quit());
        fs::remove_file(&folder.0).unwrap();
    }

    #[test]
    fn the_land_around_a_lot_is_kept_with_the_game() {
        let folder = Folder::new("land");
        let mut h = folder.game(Options { seed: Some(5), ..Default::default() });
        let site = made_up(LotUse::Homes);
        let (city, lot) = (site.city.clone(), site.lot.clone().unwrap());
        let real = h.state_mut();
        // A project on a lot that no list knows, as when the list has been made again since.
        let mut own = real.holding.city(&real.village).lots.clone();
        own.push(super::super::tests::lot(LotUse::Homes));
        real.holding.list_lots(&real.village, own);
        real.buy(site);
        let mut map = Land::of_lot(&lot).map.clone();
        map.release = "2026-12-01".into();
        real.maps.put(&city, &lot, map);
        assert!(real.save_now());
        let id = real.saves.id.clone().unwrap();
        drop(h);
        let mut h = folder.title();
        h.state_mut().open_game(&id).unwrap();
        assert_eq!(h.state().site.lot.as_ref(), Some(&lot));
        assert_eq!(h.state().land.as_ref().unwrap().map.release, "2026-12-01");
    }
}
