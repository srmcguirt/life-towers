//! The city around the projects: any city, from its own numbers.

use life_towers::city::{City, CityData, LotUse, Project};

fn chesapeake() -> &'static CityData {
    CityData::named("chesapeake-va").unwrap()
}

const DEEP_CREEK: [f64; 2] = [36.7436, -76.3463];

fn grown(seed: u64, months: u32, project: Project) -> (City, usize) {
    let mut c = City::new(chesapeake(), seed);
    let p = c.place(chesapeake().local(DEEP_CREEK));
    c.update(p, project);
    (0..months).for_each(|_| c.step(0.0));
    (c, p)
}

/// A made-up town of two neighborhoods, to show that nothing depends on Chesapeake.
fn small_town() -> &'static CityData {
    let zone = |id: &str, x: f64, jobs: &str| {
        format!(
            r#"{{"id":"{id}","at":[{x},0],"inside":true,"km2":2,"people":2500,"homes":1000,"lived_in":950,"income":60000,"workers":1200,"jobs":{jobs},"all_jobs":900,"services":120,"cars":9000,"lanes":2,"outline":[[{0},-1],[{1},-1],[{1},1],[{0},1]]}}"#,
            x - 1.0,
            x + 1.0
        )
    };
    let text = format!(
        r#"{{"name":"Two Oaks","code":"00001","currency":"€","land":"hectares","credit":"nobody","middle":[40,-90],"jobs_growth":0.01,"homes_growth":0.01,"zones":[{},{}]}}"#,
        zone("a", 0.0, "[80,5,10,60,5,40,20,10]"),
        zone("b", 2.0, "[10,0,0,5,0,5,0,0]")
    );
    Box::leak(Box::new(CityData::read(&text).unwrap()))
}

#[test]
fn a_city_starts_as_the_government_counted_it() {
    let c = City::new(chesapeake(), 1);
    assert!((240_000.0..270_000.0).contains(&c.people()), "{}", c.people());
    assert!((c.work() - 1.0).abs() < 1e-9);
    // Deep Creek's school stands in one of the city's own neighborhoods.
    let z = &chesapeake().zones[chesapeake().zone_at(chesapeake().local(DEEP_CREEK))];
    assert!(z.inside && z.outline.len() > 3);
    let (c, p) = grown(1, 0, Project::default());
    assert!(c.custom(p).iter().all(|k| (k - 1.0).abs() < 1e-9));
    assert!(c.nuisance(p).abs() < 1e-9);
}

#[test]
fn it_grows_about_as_fast_as_it_has_been_growing() {
    let (c, _) = grown(3, 240, Project::default());
    let start = City::new(chesapeake(), 3);
    let homes = c.total(|p| p.homes) / start.total(|p| p.homes);
    assert!((1.1..1.4).contains(&homes), "{homes} times the homes after 20 years");
    for (p, z) in c.places.iter().zip(&chesapeake().zones) {
        assert!(p.households <= p.homes + 1e-6, "{}: more households than homes", z.id);
        assert!([p.homes, p.jobs, p.cars, p.queue, p.crowding, p.services].iter().all(|v| v.is_finite() && *v >= 0.0), "{}: {p:?}", z.id);
    }
    // Nobody builds a new town in a swamp.
    for ((p, s), z) in c.places.iter().zip(&start.places).zip(&chesapeake().zones) {
        assert!(p.homes <= 2.5 * s.homes.max(1.0), "{}: {} homes became {}", z.id, s.homes, p.homes);
    }
    assert!(c.votes.iter().any(|v| v.yes) && c.votes.iter().any(|v| !v.yes));
}

#[test]
fn new_shops_share_the_customers_and_new_homes_bring_some() {
    let shops = |shops| grown(1, 1, Project { households: 0.0, shops });
    let ((none, p), (few, _), (many, _)) = (shops(0.0), shops(30_000.0), shops(300_000.0));
    for s in 0..8 {
        assert!(many.custom(p)[s] < few.custom(p)[s] && few.custom(p)[s] < none.custom(p)[s], "trade {s}");
        assert!(many.custom(p)[s] > 0.2, "trade {s}");
    }
    let (homes, _) = grown(1, 1, Project { households: 500.0, shops: 0.0 });
    assert!(homes.custom(p)[3] > none.custom(p)[3], "cafes live off the people nearby");
}

#[test]
fn a_big_project_is_felt_on_the_roads_and_in_the_schools() {
    let (small, p) = grown(1, 12, Project { households: 50.0, shops: 24_000.0 });
    let (big, _) = grown(1, 12, Project { households: 1_000.0, shops: 400_000.0 });
    assert!(small.nuisance(p) > 0.0 && small.nuisance(p) < 10.0, "{}", small.nuisance(p));
    assert!(big.nuisance(p) > 3.0 * small.nuisance(p));
    assert!(big.around(p).cars > small.around(p).cars + 10_000.0);
}

#[test]
fn a_recession_costs_jobs_and_slows_building() {
    let run = |mood| {
        let mut c = City::new(chesapeake(), 5);
        (0..24).for_each(|_| c.step(mood));
        (c.work(), c.total(|p| p.homes))
    };
    let (good, bad) = (run(0.0), run(-0.036));
    assert!(bad.0 < good.0 - 0.02 && bad.1 < good.1);
}

#[test]
fn several_cities_run_side_by_side() {
    let story = |seed| {
        let mut both = [City::new(chesapeake(), seed), City::new(small_town(), seed)];
        let p = both[1].place([0.5, 0.0]);
        both[1].update(p, Project { households: 30.0, shops: 10_000.0 });
        for _ in 0..120 {
            both.iter_mut().for_each(|c| c.step(0.0));
        }
        (both[0].places.clone(), both[1].places.clone(), both[1].custom(p), both[0].votes.clone())
    };
    assert_eq!(story(9), story(9));
    assert_ne!(story(9).3, story(10).3);
    // In a small town the same shops take a bigger bite.
    let (small, big) = (story(9).2[3], grown(9, 1, Project { households: 30.0, shops: 10_000.0 }));
    assert!(small < big.0.custom(big.1)[3], "{small}");
}

#[test]
fn empty_lots_can_be_taken_once_and_run_out() {
    let dir = std::env::temp_dir().join(format!("life-towers-lots-{}", std::process::id()));
    std::fs::write(&dir, "id,use,hectares,x,y,outline,streets\n001,homes,0.5,0.1,0.1,0 0 50 0 50 100 0 100,Main St:-20 -8 90 -8|Side St:-8 -20 -8 90\n002,shops,2.5,2.0,0.2,0 0 50 0 50 100 0 100,Main St:-20 -8 90 -8\n003,shops,1.0,1.9,0.1,0 0 50 0 50 100,\n").unwrap();
    let lots = small_town().lots(&dir).unwrap();
    // Neither a use nobody knows nor a list from before lots had outlines.
    for bad in ["001,castle,0.5,0.1,0.1,0 0 50 0 50 100 0 100,Main St:-20 -8 90 -8", "001,homes,0.5,0.1,0.1"] {
        std::fs::write(&dir, format!("id,use,hectares,x,y,outline,streets\n{bad}\n")).unwrap();
        assert!(small_town().lots(&dir).is_err());
    }
    std::fs::remove_file(&dir).unwrap();
    assert_eq!((small_town().land.of(1.0), chesapeake().land.of(1.0)), ("1.00 hectares".into(), "2.47 acres".into()));
    assert_eq!((lots.len(), lots[1].used_for, lots[1].zone), (3, LotUse::Shops, 1));
    assert_eq!((lots[0].ring.len(), lots[0].streets.len(), lots[2].streets.len()), (4, 2, 0));
    assert_eq!(lots[0].streets[1], ("Side St".to_owned(), vec![[-8.0, -20.0], [-8.0, 90.0]]));
    let mut c = City::new(small_town(), 2);
    c.lots = lots;
    assert!(c.claim("002") && !c.claim("002") && !c.claim("999"));
    assert_eq!(c.free_lots().count(), 2);
    (0..1200).for_each(|_| c.step(0.0));
    assert_eq!(c.free_lots().count(), 0, "a century is enough for somebody else to build");
}

#[test]
fn every_city_that_comes_with_the_game_keeps_growing_as_it_has() {
    assert!(CityData::all().len() >= 6);
    for (slug, name) in CityData::all() {
        let data = CityData::named(slug).unwrap();
        assert_eq!(&data.name, name);
        let mut c = City::new(data, 4);
        let (people, homes) = (c.people(), c.total(|p| p.homes));
        assert!(people > 5_000.0 && data.zones.iter().any(|z| z.inside && z.outline.len() > 3), "{slug}");
        assert!(data.limits.iter().all(|ring| ring.len() > 3), "{slug}");
        (0..120).for_each(|_| c.step(0.0));
        let (rate, usual) = ((c.total(|p| p.homes) / homes).powf(0.1) - 1.0, data.homes_growth);
        assert!(rate > 0.5 * usual && rate < 1.3 * usual, "{slug}: homes grow {rate} a year instead of {usual}");
        for (p, z) in c.places.iter().zip(&data.zones) {
            assert!(p.households <= p.homes + 1e-6 && [p.homes, p.jobs, p.cars, p.queue, p.crowding].iter().all(|v| v.is_finite() && *v >= 0.0), "{slug} {}: {p:?}", z.id);
        }
    }
    assert!(CityData::named("auckland-nz").unwrap().southern() && !chesapeake().southern());
}
