//! The real land around empty lots: downloaded beside the game the first time, then read from the
//! copy that was kept.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};

use bevy_egui::egui;
use life_towers::site::lots::Ground;
use life_towers::site::map::SiteMap;
use life_towers::site::around;

use super::Real;
use super::saves::Around;
use super::scene::Land;

/// Beside the lists of lots, and like those not for sharing.
const HOME: &str = "assets/cities";

enum Search {
    Running(Mutex<Receiver<Result<SiteMap, String>>>),
    /// The land as it was when the project began. Nothing replaces it for the rest of the game.
    Found(Arc<Land>),
    Failed,
}

#[derive(Default)]
pub struct Maps {
    /// By city and lot.
    all: BTreeMap<(String, String), Search>,
    /// The folder of a saved game, whose maps come before all others.
    pub kept: Option<PathBuf>,
}

impl Maps {
    /// The land around a lot. While its map is on the way, that is an empty field.
    pub fn land(&mut self, city: &str, lot: &Ground, wait: bool) -> Arc<Land> {
        let key = (city.to_owned(), lot.id.clone());
        match self.all.get(&key) {
            Some(Search::Found(land)) => return land.clone(),
            Some(Search::Running(_)) => return Arc::new(Land::of_lot(lot)),
            // Coming back to the project is a good moment to try again.
            Some(Search::Failed) | None => {}
        }
        let home = Path::new(HOME);
        let own = self.kept.as_ref().and_then(|k| around::kept(k, city, lot));
        // Tests do not go on the web.
        let map = if own.is_some() {
            own
        } else if cfg!(test) {
            None
        } else if wait {
            around::find(home, city, lot).inspect_err(|e| eprintln!("{e}")).ok()
        } else {
            around::kept(home, city, lot)
        };
        if let Some(map) = map {
            let land = Arc::new(Land::around(lot, map));
            self.all.insert(key, Search::Found(land.clone()));
            return land;
        }
        let search = if wait || cfg!(test) {
            Search::Failed
        } else {
            let (send, receive) = channel();
            let (city, lot) = (city.to_owned(), lot.clone());
            std::thread::spawn(move || send.send(around::find(Path::new(HOME), &city, &lot)));
            Search::Running(Mutex::new(receive))
        };
        self.all.insert(key, search);
        Arc::new(Land::of_lot(lot))
    }

    /// What has arrived for a lot since the last look.
    fn arrived(&mut self, city: &str, lot: &Ground) -> Option<Result<Arc<Land>, String>> {
        let search = self.all.get_mut(&(city.to_owned(), lot.id.clone()))?;
        let Search::Running(from) = search else { return None };
        let got = match from.lock().unwrap().try_recv() {
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("the download stopped".to_owned()),
            Ok(got) => got,
        };
        let land = got.map(|map| Arc::new(Land::around(lot, map)));
        *search = land.as_ref().map_or(Search::Failed, |l| Search::Found(l.clone()));
        Some(land)
    }

    fn running(&self, city: &str, lot: &Ground) -> bool {
        matches!(self.all.get(&(city.to_owned(), lot.id.clone())), Some(Search::Running(_)))
    }

    /// Every real map there is, for the saved game to keep.
    pub fn found(&self) -> Vec<Around> {
        self.all.iter().filter_map(|((city, lot), s)| if let Search::Found(land) = s { Some((city.clone(), lot.clone(), land.clone())) } else { None }).collect()
    }

    #[cfg(test)]
    pub fn put(&mut self, city: &str, lot: &Ground, map: SiteMap) {
        self.all.insert((city.to_owned(), lot.id.clone()), Search::Found(Arc::new(Land::around(lot, map))));
    }
}

impl Real {
    /// Put the real land on screen as soon as it is here.
    pub fn look_around(&mut self, ctx: &egui::Context) {
        let Some(lot) = &self.site.lot else { return };
        match self.maps.arrived(&self.site.city, lot) {
            Some(Ok(land)) => {
                self.land = Some(land);
                self.saves.news = true;
            }
            Some(Err(e)) => {
                eprintln!("{e}");
                self.status = "The land around this lot could not be downloaded. You can build here all the same.".into();
            }
            None if self.maps.running(&self.site.city, lot) => ctx.request_repaint_after(std::time::Duration::from_millis(250)),
            None => {}
        }
    }

    /// Why there is nothing around the lot on screen, if that is so.
    pub fn no_land(&self) -> Option<&'static str> {
        let (lot, land) = (self.site.lot.as_ref()?, self.land.as_ref()?);
        if self.maps.running(&self.site.city, lot) {
            return Some("Fetching the real land around this lot...");
        }
        land.map.release.is_empty().then_some("The real land around this lot is not here. Only its streets are.")
    }
}

#[cfg(test)]
mod tests {
    use super::super::Options;
    use super::super::tests::made_up;
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use life_towers::city::LotUse;

    /// The maps name none of their sources, because the menus do.
    #[test]
    fn a_line_on_the_map_says_only_when_the_land_is_not_there() {
        let mut real = Real::new(Options { seed: Some(5), ..Default::default() });
        let site = made_up(LotUse::Homes);
        real.holding.list_lots(&real.village, vec![super::super::tests::lot(LotUse::Homes)]);
        let mut h = Harness::builder().with_size([1560.0, 960.0]).build_ui_state(|ui, real: &mut Real| real.draw(ui), real);
        h.run_steps(3);
        let says = |h: &Harness<'static, Real>, text: &str| h.query_all_by_label_contains(text).next().is_some();
        let clear = |h: &Harness<'static, Real>| ["land around this lot", "OpenStreetMap", "Census", "City of Chesapeake"].iter().all(|t| !says(h, t));
        assert!(clear(&h), "at the school");
        h.state_mut().buy(site.clone());
        h.run_steps(2);
        assert!(says(&h, "The real land around this lot is not here"), "tests never go on the web");
        let lot = site.lot.as_ref().unwrap();
        let (send, receive) = channel();
        h.state_mut().maps.all.insert((site.city.clone(), lot.id.clone()), Search::Running(Mutex::new(receive)));
        h.run_steps(2);
        assert!(says(&h, "Fetching the real land around this lot"));
        let mut map = Land::of_lot(lot).map.clone();
        (map.release, map.credit) = ("2026-12-01".into(), "OpenStreetMap contributors".into());
        send.send(Ok(map)).unwrap();
        h.run_steps(3);
        assert!(clear(&h), "on a lot");
        h.state_mut().town.open = true;
        h.run_steps(4);
        h.get_by_label_contains("People on each square kilometer.");
        assert!(clear(&h), "on the city map");
    }

    #[test]
    fn land_that_has_arrived_stays_the_same_for_the_rest_of_the_game() {
        let site = made_up(LotUse::Homes);
        let lot = site.lot.as_ref().unwrap();
        let mut maps = Maps::default();
        let (send, receive) = channel();
        maps.all.insert((site.city.clone(), lot.id.clone()), Search::Running(Mutex::new(receive)));
        assert!(maps.arrived(&site.city, lot).is_none());
        assert!(maps.land(&site.city, lot, false).map.release.is_empty(), "an empty field for now");
        let mut map = Land::of_lot(lot).map.clone();
        map.release = "old".into();
        send.send(Ok(map.clone())).unwrap();
        let first = maps.arrived(&site.city, lot).unwrap().unwrap();
        // The real world moves on.
        map.release = "new".into();
        send.send(Ok(map)).unwrap_err();
        assert!(maps.arrived(&site.city, lot).is_none());
        let later = maps.land(&site.city, lot, false);
        assert!(Arc::ptr_eq(&first, &later));
        assert_eq!(later.map.release, "old");
    }
}
