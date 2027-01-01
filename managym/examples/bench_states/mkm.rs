use super::msh::choose;
use super::{
    actions, advance_to, before_resolution, combat, follow, hob, reach, settle, until, Action,
    ActionSpaceKind, AttachmentTarget, CounterKind, Env, PlayerId, Recipe, Seat, State, ZoneType,
};
use managym::{
    flow::trigger::{ExileLink, ExileReturn},
    state::{
        ability::AbilitySet,
        card::{Keyword, Keywords, Restriction, SpellProfile, StaticAbility, StaticScope},
        effect::{Affected, ContinuousEffect, EffectDuration, Modification},
        mana::{Mana, ManaCost},
        permanent::Designation,
        player::ManaPayment,
        predicate::GraveyardArrival,
    },
};

const BRANCH: &str = "Branch of Vitu-Ghazi";
const GARDEN: &str = "Buried in the Garden";
const KAYA: &str = "Kaya, Spirits' Justice";
const PROOF: &str = "Case of the Pilfered Proof";
const HOTHOUSE: &str = "Case of the Locked Hothouse";

pub(super) const STATES: &[State] = &[
    State::new("mkm-tolsimir-bears", "Same combat as mkm-tolsimir with Bears in place of Wolves to omit pair requirements"),
    State::new("mkm-tolsimir", "Tolsimir and N Wolves attack into 2N blockers with menace and a required block"),
    State::new("mkm-pride", "Price Pride with N countered Ogres and Anthem of Champions"),
    State::new("mkm-rookie", "Rise returns N Spiders beside N mixed Rookie, Vampire and Gorehound listeners"),
    State::new("mkm-gossip", "N Gossips, manifests and mixed spells with Island and Forest"),
    State::new("mkm-yarus", "Pyroclasm kills N manifests beside Yarus and N Sentries"),
    State::new("mkm-vannifar", "Vannifar chooses between N hand cards and growing N manifests"),
    State::new("mkm-kylox", "Kylox sacrifices N Elves to exile N Bolts"),
    State::new("mkm-buzzcrusher", "Buzzcrusher chooses among N nonbasics per player"),
    State::new("mkm-laundry", "Lumbering Laundry sees N opposing disguised Detectives"),
    State::new("mkm-niv-guildpact", "Niv attacks alongside a board of N one-, two- and three-color creatures"),
    State::new("mkm-massacre-girl", "Poison the Waters kills N Elves facing N Ogres with wither"),
    State::new("mkm-turnup-triggers", "Turn up one of N Detectives under three watchers"),
    State::new("mkm-rakdos", "Rakdos offers a sacrifice from N opposing Ogres"),
    State::new("mkm-incinerator-auto", "Incinerator chooses maximum evidence X with 2N interchangeable Gray Ogres"),
    State::new("mkm-incinerator", "Incinerator of the Guilty chooses evidence X from N Gray Ogres and N Wind Drakes"),
    State::new("mkm-izoni", "Izoni sacrifices four of N distinguishable Soldiers"),
    State::new("mkm-glint", "Glint Weaver divides three counters among creatures beside N Ogres"),
    State::new("mkm-codebreaker-fixed", "As mkm-codebreaker with four graveyard instants at every size"),
    State::new("mkm-codebreaker", "N disguised Codebreakers, N more in hand, N Maskmaker discounts and N graveyard instants"),
    State::new("mkm-scapegoat", "Song of Totentanz makes N Rats beside a suspected Frantic Scapegoat"),
    State::new("mkm-unraveler", "Conspiracy Unraveler with N Crimestopper Sprites and N graveyard creatures"),
    State::new("mkm-vindicator", "Disguise X with N+4 Plains and N creatures each in play and in the graveyard"),
    State::new("mkm-falcon", "Coveted Falcon gives away N creatures"),
    State::new("mkm-etrata", "Etrata grants abilities to N creatures cloaked from the opposing library"),
    State::new("mkm-anzrag", "Anzrag must be blocked in successive combats with N Walls per side"),
    State::new("mkm-warden", "Crowd-Control Warden turns up beside N creatures and Doubling Season"),
    State::new(
        "mkm-delve",
        "Treasure Cruise beside Scene of the Crime and Polygraph Orb with 3N graveyard cards",
    ),
    State::new(
        "mkm-inheritance",
        "Pyroclasm hits N creatures, granting access to 2N exiled cards",
    ),
    State::new(
        "mkm-dots",
        "Connecting the Dots returns N face-down cards after N attackers",
    ),
    State::new(
        "mkm-voltstrider",
        "Kylox's Voltstrider attacks with N linked spells and fresh evidence",
    ),
    State::new("mkm-maze", "Lost in the Maze taps half of N creatures"),
    State::new(
        "mkm-masquerade",
        "Wrath of God kills N impostors beside Illicit Masquerade",
    ),
    State::new(
        "mkm-tokens",
        "Declare attacks with N tokens, alternating Soldiers and Goblins",
    ),
    State::new(
        "mkm-dress-down",
        "As mkm-disguise with Dress Down removing abilities from creatures but not face-up Equipment",
    ),
    State::new(
        "mkm-disguise",
        "N Concealed Weapons cast face down under four Assemble the Players",
    ),
    State::new(
        "mkm-garden",
        "N Gardens stacked four per Hallowed Fountain to pay for Niv-Mizzet Reborn",
    ),
    State::new(
        "mkm-branch",
        "N disguised Branches, N cloaked Ogres and N Branches in hand with step and turn mana",
    ),
    State::new(
        "mkm-cases",
        "Lingering Souls under N solved Pilfered Proofs and N solved Locked Hothouses with lands on top",
    ),
    State::new(
        "mkm-justice",
        "Kaya watches Lantern of the Lost exile N creatures beside N tokens",
    ),
    State::new(
        "mkm-masks",
        "Guttersnipe pings then attacks alongside N other creatures before Burning Masks checks sources",
    ),
    State::new(
        "mkm-expose",
        "Expose the Culprit cloaks N Gray Ogres given disguise",
    ),
    State::new(
        "mkm-officious",
        "Officious Interrogation investigates for N creatures split across both players",
    ),
    State::new(
        "mkm-robbery",
        "Outrageous Robbery exiles N Lightning Bolts face down with mana to cast them",
    ),
    State::new(
        "mkm-reenact",
        "Reenact the Crime targets Demand Answers among N discarded nonlands with a card to discard",
    ),
    State::new(
        "mkm-eliminate",
        "Eliminate the Impossible removes suspicion from N opposing Gray Ogres",
    ),
    State::new("mkm-voja", "Voja attacks beside Doubling Season and N creatures, three Elves per Wolf"),
    State::new("mkm-melek", "Melek prices N Divinations with 2N graveyard instants before and after the first cast"),
    State::new("mkm-tomik", "N Gray Ogres attack Ajani while Tomik watches"),
];

pub(super) fn seats(name: &str, n: usize, seats: &mut [Seat; 2]) {
    let [a, b] = seats;
    b.add("Mountain", 1);
    b.hand.push("Lightning Bolt".into());
    match name {
        "mkm-voja" => {
            a.add("Voja, Jaws of the Conclave", 1);
            a.add("Doubling Season", 1);
            a.add("Druid of the Cowl", n - n / 4);
            a.add("Ambush Wolf", n / 4);
        }
        "mkm-melek" => {
            a.add("Melek, Reforged Researcher", 1);
            a.graveyard = vec!["Opt".into(); 2 * n];
            a.hand = vec!["Divination".into(); n];
        }
        "mkm-tomik" => {
            a.add("Gray Ogre", n);
            b.add("Tomik, Wielder of Law", 1);
            b.add("Ajani, Caller of the Pride", 1);
        }
        "mkm-tolsimir" | "mkm-tolsimir-bears" => {
            a.add("Tolsimir, Midnight's Light", 1);
            let token = if name == "mkm-tolsimir" {
                "token.wolf_2_2_g"
            } else {
                "token.bear_2_2_g"
            };
            a.tokens = vec![token.into(); n];
            b.add("Gray Ogre", 2 * n - 1);
            b.tokens
                .push("token.beast_4_4_w_cant_attack_or_block_alone".into());
        }
        "mkm-pride" => {
            a.add("Gray Ogre", n);
            a.add("Anthem of Champions", 1);
            a.add("Forest", 1);
            a.hand.push("The Pride of Hull Clade".into());
        }
        "mkm-rookie" => {
            a.cycle(
                &[
                    "Sharp-Eyed Rookie",
                    "Wispdrinker Vampire",
                    "Snarling Gorehound",
                ],
                n,
            );
            a.graveyard = vec!["Giant Spider".into(); n];
            a.hand.push("Rise of the Dark Realms".into());
        }
        "mkm-gossip" | "mkm-yarus" | "mkm-vannifar" => {
            a.manifests = n;
            a.library_top = vec!["Undercover Crocodelf".into(); n];
            match name {
                "mkm-gossip" => {
                    a.add("Tin Street Gossip", n);
                    a.add("Island", 1);
                    a.add("Forest", 3);
                    a.hand = ["Undercover Crocodelf", "Giant Spider"]
                        .into_iter()
                        .cycle()
                        .take(n)
                        .map(String::from)
                        .collect();
                }
                "mkm-yarus" => {
                    a.add("Yarus, Roar of the Old Gods", 1);
                    a.add("Sumala Sentry", n);
                    a.hand.push("Pyroclasm".into());
                }
                _ => {
                    a.add("Vannifar, Evolved Enigma", 1);
                    a.hand = super::GRAVEYARD
                        .iter()
                        .chain(super::CASCADE)
                        .chain(super::CASCADE_ENGINES)
                        .cycle()
                        .take(n)
                        .map(|s| s.to_string())
                        .collect();
                }
            }
        }
        "mkm-kylox" => {
            a.add("Kylox, Visionary Inventor", 1);
            a.add("Llanowar Elves", n);
            a.library_top = vec!["Lightning Bolt".into(); n];
        }
        "mkm-buzzcrusher" => {
            a.hand.push("Krenko's Buzzcrusher".into());
            for seat in [a, b] {
                seat.add("Hallowed Fountain", n);
                seat.library_top.push("Forest".into());
            }
        }
        "mkm-laundry" => {
            a.add("Lumbering Laundry", 1);
            a.add("Mountain", 1);
            a.hand.push("Lightning Bolt".into());
            b.add("Exit Specialist", n);
        }
        "mkm-niv-guildpact" => {
            a.add("Niv-Mizzet, Guildpact", 1);
            a.cycle(
                &[
                    "Gray Ogre",
                    "Swiftblade Vindicator",
                    "Mantis Rider",
                    "Likeness Looter",
                ],
                n,
            );
        }
        "mkm-massacre-girl" => {
            a.add("Massacre Girl, Known Killer", 1);
            a.add("Gray Ogre", n);
            b.add("Llanowar Elves", n);
            a.hand.push("Poison the Waters".into());
        }
        "mkm-turnup-triggers" => {
            for watcher in [
                "Pyrotechnic Performer",
                "Perimeter Enforcer",
                "Projektor Inspector",
            ] {
                a.add(watcher, 1);
            }
            a.add("Exit Specialist", n);
        }
        "mkm-rakdos" => {
            a.add("Rakdos, Patron of Chaos", 1);
            b.add("Gray Ogre", n);
        }
        "mkm-incinerator" | "mkm-incinerator-auto" => {
            a.add("Incinerator of the Guilty", 1);
            // Keep the opening hand land-rich so trivial skipping stops in the first main phase.
            a.library_top = vec!["Plains".into(); 2 * n];
            let other = if name == "mkm-incinerator" {
                "Wind Drake"
            } else {
                "Gray Ogre"
            };
            a.graveyard = ["Gray Ogre", other]
                .into_iter()
                .cycle()
                .take(2 * n)
                .map(String::from)
                .collect();
        }
        "mkm-izoni" => {
            a.add("Izoni, Center of the Web", 1);
            a.cycle(&["token.soldier"], n);
        }
        "mkm-glint" => {
            a.hand.push("Glint Weaver".into());
            a.add("Gray Ogre", n);
        }
        "mkm-codebreaker" | "mkm-codebreaker-fixed" => {
            a.add("Goblin Maskmaker", 1);
            a.add("Karlov Watchdog", 1);
            a.library_top = vec!["Plains".into(); 3 * n];
            a.hand = vec!["Fugitive Codebreaker".into(); 2 * n];
            // Keep the same deck and opening hand across both measurements.
            a.graveyard = vec!["Lightning Bolt".into(); n];
            if name == "mkm-codebreaker-fixed" && n > 4 {
                a.library_top.extend(a.graveyard.split_off(4));
            }
        }
        "mkm-scapegoat" => {
            a.hand = vec!["Frantic Scapegoat".into(), "Song of Totentanz".into()];
        }
        "mkm-unraveler" => {
            a.add("Conspiracy Unraveler", 1);
            a.hand = vec!["Crimestopper Sprite".into(); n];
            a.graveyard = vec!["Gray Ogre".into(); n];
            b.add("Gray Ogre", 1);
        }
        "mkm-vindicator" => {
            a.hand.push("Aurelia's Vindicator".into());
            a.add("Plains", n + 4);
            a.add("Gray Ogre", n);
            a.graveyard = hob::distinct_cards(n, |c| c.types.is_creature() && c.inset.is_none());
        }
        "mkm-falcon" => {
            a.hand.push("Coveted Falcon".into());
            a.add("Gray Ogre", n);
            a.library_top = vec!["Forest".into(); n];
        }
        "mkm-etrata" => {
            a.add("Etrata, Deadly Fugitive", 1);
            b.library_top = hob::distinct_cards(n, |c| c.types.is_creature() && c.inset.is_none());
        }
        "mkm-anzrag" => {
            a.add("Anzrag, the Quake-Mole", 1);
            a.add("Wall of Omens", n);
            b.add("Wall of Omens", n);
        }
        "mkm-warden" => {
            a.hand.push("Crowd-Control Warden".into());
            a.add("Gray Ogre", n);
            a.add("Doubling Season", 1);
        }
        "mkm-garden" => {
            a.add("Hallowed Fountain", n.div_ceil(4));
            a.add(GARDEN, n);
            a.hand.push("Niv-Mizzet Reborn".into());
        }
        "mkm-branch" => {
            a.hand = vec![BRANCH.into(); 2 * n];
            a.library_top = vec!["Gray Ogre".into(); n];
        }
        "mkm-cases" => {
            a.add(PROOF, n);
            a.add(HOTHOUSE, n);
            a.hand.push("Lingering Souls".into());
            a.library_top = vec!["Forest".into(); n + 1];
        }
        "mkm-justice" => {
            a.add(KAYA, 1);
            a.add("Lantern of the Lost", 1);
            a.graveyard = hob::vanilla_creatures(n);
            a.cycle(&["token.soldier", "token.goblin_1_1_r"], n);
        }
        "mkm-masks" => {
            a.add("Case of the Burning Masks", 1);
            a.add("Guttersnipe", 1);
            a.add("Gray Ogre", n);
            a.add("Mountain", 2);
            a.hand = vec!["Crash Through".into(), "Lightning Bolt".into()];
        }
        "mkm-expose" => {
            a.add("Gray Ogre", n);
            a.hand.push("Expose the Culprit".into());
        }
        "mkm-officious" => {
            a.add("Gray Ogre", n / 2);
            b.add("Gray Ogre", n - n / 2);
            a.hand.push("Officious Interrogation".into());
        }
        "mkm-robbery" => {
            b.library_top = vec!["Lightning Bolt".into(); n];
            a.hand.push("Outrageous Robbery".into());
        }
        "mkm-reenact" => {
            a.graveyard = [
                "Demand Answers",
                "Lightning Bolt",
                "Counterspell",
                "Shivan Dragon",
                "Giant Growth",
                "Day of Judgment",
                "Pyroclasm",
                "Wrath of God",
            ]
            .iter()
            .chain(super::CREATURES)
            .cycle()
            .take(n)
            .map(|card| (*card).into())
            .collect();
            a.hand = vec!["Reenact the Crime".into(), "Forest".into()];
        }
        "mkm-eliminate" => {
            b.add("Gray Ogre", n);
            a.hand.push("Eliminate the Impossible".into());
        }
        "mkm-delve" => {
            a.add("Scene of the Crime", 1);
            a.add("Polygraph Orb", 1);
            a.add("Gray Ogre", 1);
            a.add("Island", 1);
            a.fill_graveyard(3 * n);
            a.hand.push("Treasure Cruise".into());
        }
        "mkm-inheritance" => {
            for card in ["Expedited Inheritance", "Chalk Outline", "Soul Enervation"] {
                a.add(card, 1);
            }
            a.add("Gray Ogre", n);
            a.add("Mountain", 1);
            a.hand.push("Pyroclasm".into());
            a.library_top = vec!["Lightning Bolt".into(); 2 * n];
        }
        "mkm-dots" => {
            a.add("Connecting the Dots", 1);
            a.add("Mountain", 2);
            a.add("Gray Ogre", n);
            a.hand.push("Forest".into());
            a.library_top = vec!["Gray Ogre".into(); n];
        }
        "mkm-voltstrider" => {
            a.add("Kylox's Voltstrider", 1);
            a.add("Mountain", 1);
            a.graveyard = vec!["Lightning Bolt".into(); n];
            a.graveyard.push("Shivan Dragon".into());
        }
        "mkm-maze" => {
            a.add("Gray Ogre", n);
            a.hand.push("Lost in the Maze".into());
        }
        "mkm-masquerade" => {
            a.add("Illicit Masquerade", 1);
            a.add("Gray Ogre", n);
            a.hand.push("Wrath of God".into());
        }
        "mkm-tokens" => a.cycle(&["token.soldier", "token.goblin_1_1_r"], n),
        "mkm-disguise" | "mkm-dress-down" => {
            a.add("Assemble the Players", 4);
            if name == "mkm-dress-down" {
                a.add("Dress Down", 1);
            }
            a.add("Mountain", 1);
            a.hand = vec!["Concealed Weapon".into(); n];
            a.library_top.push("Concealed Weapon".into());
        }
        _ => unreachable!(),
    }
}

pub(super) fn prepare(r: &Recipe, env: &mut Env) {
    // A landless opening hand can skip the first turn before setup.
    if matches!(r.state.as_str(), "mkm-melek" | "mkm-voja" | "mkm-tomik") {
        env.scenario_refresh().unwrap();
        *env = until(env.fork().unwrap(), "active main phase", |e| {
            let turn = &e.fixture_game_mut().state.turn;
            turn.active_player == PlayerId(0) && turn.current_step_kind() == super::StepKind::Main
        });
    }
    let g = env.fixture_game_mut();
    g.mana_payment[0] = ManaPayment::Auto;
    let pool = match r.state.as_str() {
        "mkm-melek" => "2UU",
        "mkm-tomik" => {
            let ajani = super::msh::permanent(env, "Ajani, Caller of the Pride");
            env.fixture_game_mut().state.permanents[ajani]
                .as_mut()
                .unwrap()
                .change_counters(CounterKind::Loyalty, 4);
            return;
        }
        "mkm-rookie" => {
            g.state.players[1].life = 1000;
            "7BB"
        }
        "mkm-yarus" => "1R",
        "mkm-pride" => {
            let state = &mut *g.state;
            for p in state.permanents.iter_mut().flatten() {
                if state.objects[p.object.slot()].name == "Gray Ogre" {
                    p.change_counters(CounterKind::PlusOnePlusOne, 1);
                }
            }
            return;
        }
        "mkm-tolsimir" | "mkm-tolsimir-bears" => {
            let state = &mut *g.state;
            // Keep targets distinct so the last N blockers each get a requirement.
            for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
                if state.objects[p.object.slot()].name == "Gray Ogre" {
                    p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
                }
            }
            let attacker = state
                .permanents
                .iter()
                .flatten()
                .find(|p| state[p.object].name == "Tolsimir, Midnight's Light")
                .unwrap()
                .object;
            for modification in [
                Modification::AddKeywords(Keywords::of(&[Keyword::Menace])),
                Modification::GrantStatic(Box::new(StaticAbility::restriction(
                    StaticScope::This,
                    Restriction::MustBeBlocked,
                ))),
            ] {
                let timestamp = state.id_gen.next_timestamp();
                state.effects.push(ContinuousEffect {
                    timestamp,
                    source: None,
                    controller: PlayerId(0),
                    affected: Affected::Object(attacker),
                    modification,
                    duration: EffectDuration::EndOfTurn,
                    source_object: None,
                });
            }
            return;
        }
        "mkm-rakdos" => {
            // Keep both sacrifices visible under trivial choice skipping.
            let state = &mut *g.state;
            for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
                if state.objects[p.object.slot()].name == "Gray Ogre" {
                    p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
                }
            }
            return;
        }
        "mkm-glint" => "5GG",
        "mkm-izoni" => {
            let state = &mut *g.state;
            for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
                if state.objects[p.object.slot()].name == "Soldier Token" {
                    p.change_counters(CounterKind::PlusOnePlusOne, i as i32 + 1);
                }
            }
            return;
        }
        "mkm-buzzcrusher" => "2RR",
        "mkm-massacre-girl" => "1B",
        "mkm-laundry" | "mkm-turnup-triggers" => {
            let state = &mut *g.state;
            for p in state.permanents.iter_mut().flatten() {
                let obj = &mut state.objects[p.object.slot()];
                if obj.name == "Exit Specialist" {
                    p.entered_face_down = true;
                    obj.turn_face_down(
                        managym::state::card::PrintedCharacteristics::cloaked().clone(),
                    );
                }
            }
            if r.state == "mkm-laundry" {
                "2"
            } else {
                "1U"
            }
        }
        "mkm-codebreaker" | "mkm-codebreaker-fixed" => &"R".repeat(3 * r.size + 6),
        "mkm-scapegoat" => &format!("{}RR", r.size),
        "mkm-garden" => {
            let state = &mut *g.state;
            let lands: Vec<_> = state
                .zones
                .battlefield_objects(PlayerId(0))
                .iter()
                .copied()
                .filter(|&id| state[id].name == "Hallowed Fountain")
                .collect();
            for (i, p) in state
                .permanents
                .iter_mut()
                .flatten()
                .filter(|p| state.objects[p.object.slot()].name == GARDEN)
                .enumerate()
            {
                p.attached_to = Some(AttachmentTarget::Permanent(lands[i / 4]));
            }
            return;
        }
        "mkm-anzrag" => "3RRGG",
        "mkm-vindicator" => "3",
        "mkm-falcon" => "UUUUU",
        "mkm-warden" => "GGGGWWWW",
        "mkm-branch" | "mkm-etrata" => {
            let owner = if r.state == "mkm-etrata" {
                PlayerId(1)
            } else {
                PlayerId(0)
            };
            for _ in 0..r.size {
                let top = *g
                    .state
                    .zones
                    .zone_objects(ZoneType::Library, owner)
                    .last()
                    .unwrap();
                g.cloak(top, PlayerId(0));
            }
            if r.state == "mkm-etrata" {
                "2UB"
            } else {
                "60"
            }
        }
        "mkm-cases" => {
            let state = &mut *g.state;
            for p in state.permanents.iter_mut().flatten() {
                if matches!(
                    state.objects[p.object.slot()].name.as_str(),
                    PROOF | HOTHOUSE
                ) {
                    p.set_designation(managym::state::permanent::Designation::Solved, true);
                }
            }
            "2W"
        }
        "mkm-justice" => {
            let state = &mut *g.state;
            for p in state.permanents.iter_mut().flatten() {
                if state.objects[p.object.slot()].name == KAYA {
                    p.change_counters(CounterKind::Loyalty, 3);
                }
            }
            "1"
        }
        "mkm-masks" => {
            g.state.players[1].life = 200;
            return;
        }
        "mkm-expose" => {
            // As in the card witness, grant disguise to a creature for mode two.
            let state = &mut *g.state;
            for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
                if p.controller != PlayerId(0) {
                    continue;
                }
                p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
                state.objects[p.object.slot()]
                    .statics
                    .push(StaticAbility::Disguise(ManaCost::parse("{1}")));
            }
            "3R"
        }
        "mkm-officious" => "2WUWU",
        "mkm-robbery" => "66BB",
        "mkm-reenact" => {
            let state = &mut *g.state;
            for &object in state
                .zones
                .zone_objects(ZoneType::Graveyard, PlayerId(0))
                .iter()
            {
                state
                    .turn
                    .record_graveyard_arrival(object, GraveyardArrival::Discarded);
            }
            "1UUU"
        }
        "mkm-eliminate" => {
            let state = &mut *g.state;
            for p in state.permanents.iter_mut().flatten() {
                if state.objects[p.object.slot()].name != "Gray Ogre" {
                    continue;
                }
                p.set_designation(Designation::Suspected, true);
                let timestamp = state.id_gen.next_timestamp();
                for modification in [
                    Modification::AddKeywords(Keywords::of(&[Keyword::Menace])),
                    Modification::GrantStatic(Box::new(StaticAbility::restriction(
                        StaticScope::This,
                        Restriction::CantBlock,
                    ))),
                ] {
                    state.effects.push(ContinuousEffect {
                        timestamp,
                        source: None,
                        controller: p.controller,
                        affected: Affected::Object(p.object),
                        modification,
                        duration: EffectDuration::WhileAffectedHasDesignation(
                            Designation::Suspected,
                        ),
                        source_object: None,
                    });
                }
            }
            "3U"
        }
        "mkm-inheritance" => "1RRR",
        "mkm-maze" => {
            // Distinct targets keep each pick visible under trivial skipping.
            let state = &mut *g.state;
            for (i, p) in state.permanents.iter_mut().flatten().enumerate() {
                if state.objects[p.object.slot()].name == "Gray Ogre" {
                    p.change_counters(CounterKind::PlusOnePlusOne, i as i32);
                }
            }
            "12UU"
        }
        "mkm-masquerade" => {
            let state = &mut *g.state;
            for p in state.permanents.iter_mut().flatten() {
                if state.objects[p.object.slot()].name == "Gray Ogre" {
                    p.change_counters(CounterKind::Impostor, 1);
                }
            }
            "2WW"
        }
        "mkm-disguise" | "mkm-dress-down" => "60R",
        "mkm-voltstrider" => {
            let source = g.state.zones.battlefield_objects(PlayerId(0))[0];
            let ability_set = AbilitySet::Printed(g.state[source].definition_id);
            let turn = g.state.turn.turn_number;
            for card in g
                .state
                .zones
                .zone_objects(ZoneType::Graveyard, PlayerId(0))
                .to_vec()
            {
                if g.state[card].name == "Lightning Bolt" {
                    let exiled_object = g.move_object(card, ZoneType::Exile);
                    g.state.exile_links.push(ExileLink {
                        source,
                        ability_set,
                        exiled_object,
                        turn,
                        returns: ExileReturn::Never,
                    });
                }
            }
            return;
        }
        _ => return,
    };
    g.state.players[0].mana_pool.add(&Mana::parse(pool), None);
}

pub(super) fn attack_ajani(action: &Action) -> bool {
    use managym::state::game_object::AttackTarget;
    matches!(
        action,
        Action::DeclareAttacker {
            attack: Some(AttackTarget::Permanent(_)),
            ..
        }
    )
}

pub(super) fn checkpoints(root: &Env, r: &Recipe) -> Vec<(String, Env)> {
    let mut rows = Vec::new();
    let n = r.size;
    match r.state.as_str() {
        "mkm-melek" => {
            rows.push(("priority".into(), root.fork().unwrap()));
            let resolution = before_resolution(follow(root, &[("cast", 0)]), false);
            let after = follow(&resolution, &[("resolve", 0)]);
            rows.push(("resolution".into(), resolution));
            rows.push(("after".into(), after));
        }
        "mkm-tomik" => {
            let mut e = combat(root, false).unwrap();
            for i in 0..n {
                if i + 1 == n {
                    rows.push(("last-attacker".into(), e.fork().unwrap()));
                }
                choose(&mut e, attack_ajani);
            }
            if n >= 2 {
                rows.push(("resolution".into(), before_resolution(e, false)));
            }
        }
        "mkm-tolsimir-bears" => {
            let mut e = combat(root, true).unwrap();
            assert!(!e.fixture_game_mut().state.effects.has_block_requirement());
            rows.push(("blocks".into(), e));
        }
        "mkm-tolsimir" => {
            let mut e = combat(root, false).unwrap();
            let mut targets = 0;
            for _ in 0..512 {
                match e.action_space_kind().unwrap() {
                    ActionSpaceKind::DeclareBlocker => break,
                    ActionSpaceKind::DeclareAttacker => choose(&mut e, |a| {
                        matches!(
                            a,
                            Action::DeclareAttacker {
                                attack: Some(_),
                                ..
                            }
                        )
                    }),
                    ActionSpaceKind::ChooseTarget => {
                        let index = actions(&mut e)
                            .iter()
                            .enumerate()
                            .filter(|(_, a)| matches!(a, Action::ChooseTarget { .. }))
                            .nth(targets + n)
                            .unwrap()
                            .0;
                        e.step(index as i64).unwrap();
                        targets += 1;
                    }
                    _ => {
                        let i = super::first_action(&mut e, "resolve").unwrap_or(0);
                        e.step(i as i64).unwrap();
                    }
                }
            }
            assert_eq!(targets, n);
            assert_eq!(e.action_space_kind(), Some(ActionSpaceKind::DeclareBlocker));
            assert!(e.fixture_game_mut().state.effects.has_block_requirement());
            rows.push(("blocks".into(), e));
        }
        "mkm-gossip" => rows.push(("turn-up".into(), root.fork().unwrap())),
        "mkm-pride" => rows.push(("priority".into(), root.fork().unwrap())),
        "mkm-rookie" | "mkm-yarus" => {
            let resolution = before_resolution(follow(root, &[("cast", 0)]), false);
            rows.push(("resolution".into(), resolution.fork().unwrap()));
            rows.push(("resolve-batch".into(), resolution));
        }
        "mkm-vannifar" => {
            let modal = advance_to(root.fork().unwrap(), ActionSpaceKind::Modal);
            let pick = advance_to(
                follow(&modal, &[("choice", 0)]),
                ActionSpaceKind::LookAndSelect,
            );
            rows.push(("hand".into(), pick));
            rows.push((
                "resolution".into(),
                before_resolution(follow(&modal, &[("choice", 1)]), false),
            ));
        }
        "mkm-kylox" | "mkm-niv-guildpact" | "mkm-voja" => {
            let kylox = r.state == "mkm-kylox";
            let mut e = combat(root, false).unwrap();
            let attacker = super::msh::permanent(
                &mut e,
                if kylox {
                    "Kylox, Visionary Inventor"
                } else if r.state == "mkm-voja" {
                    "Voja, Jaws of the Conclave"
                } else {
                    "Niv-Mizzet, Guildpact"
                },
            );
            let attacks = |a: &Action| matches!(a, Action::DeclareAttacker { permanent, attack: Some(_), .. } if *permanent == attacker);
            e = until(e, "attacker", |e| actions(e).iter().any(attacks));
            rows.push(("attack".into(), e.fork().unwrap()));
            choose(&mut e, attacks);
            while e.action_space_kind() == Some(ActionSpaceKind::DeclareAttacker) {
                choose(&mut e, |a| {
                    matches!(a, Action::DeclareAttacker { attack: None, .. })
                });
            }
            if r.state == "mkm-voja" {
                let resolution = before_resolution(e, false);
                let mut after = follow(&resolution, &[("resolve", 0)]);
                let counters = (2 * (n - n / 4)) as i32;
                assert_eq!(
                    after
                        .fixture_game_mut()
                        .state
                        .permanents
                        .iter()
                        .flatten()
                        .filter(|p| p.counter_count(CounterKind::PlusOnePlusOne) == counters)
                        .count(),
                    n + 1
                );
                rows.push(("resolution".into(), resolution));
            } else if kylox {
                let resolution = before_resolution(e, false);
                e = follow(&resolution, &[("resolve", 0)]);
                rows.push(("resolve-batch".into(), resolution));
                for i in 0..n {
                    let label = match i {
                        0 => Some("first"),
                        _ if i + 1 == n => Some("last"),
                        _ if i == n / 2 => Some("middle"),
                        _ => None,
                    };
                    if let Some(label) = label {
                        rows.push((label.into(), e.fork().unwrap()));
                    }
                    choose(&mut e, |a| matches!(a, Action::SelectCard { .. }));
                }
                assert_eq!(
                    e.fixture_game_mut()
                        .state
                        .zones
                        .zone_objects(ZoneType::Exile, PlayerId(0))
                        .len(),
                    n
                );
                rows.push(("cast-offer".into(), e));
            } else {
                e = advance_to(e, ActionSpaceKind::ChooseTarget);
                for player in [1, 0] {
                    rows.push((format!("target-{player}"), e.fork().unwrap()));
                    choose(
                        &mut e,
                        |a| matches!(a, Action::ChooseTarget { target: super::Target::Player(p), .. } if *p == PlayerId(player)),
                    );
                }
                rows.push(("resolution".into(), before_resolution(e, false)));
            }
        }
        "mkm-massacre-girl" | "mkm-buzzcrusher" => {
            let entry = before_resolution(follow(root, &[("cast", 0)]), false);
            let mut e = follow(&entry, &[("resolve", 0)]);
            rows.push(("resolution".into(), entry));
            if r.state == "mkm-buzzcrusher" {
                let trigger = before_resolution(e, false);
                e = follow(&trigger, &[("resolve", 0)]);
                rows.push(("resolve-batch".into(), trigger));
                for i in 0..2 {
                    rows.push((format!("land-{i}"), e.fork().unwrap()));
                    choose(&mut e, |a| matches!(a, Action::SelectCard { .. }));
                }
                for player in 0..2 {
                    assert_eq!(e.current_agent_index().unwrap(), player);
                    choose(&mut e, |a| matches!(a, Action::ChooseMode { mode: 0, .. }));
                    rows.push((format!("search-{player}"), e.fork().unwrap()));
                    choose(&mut e, |a| matches!(a, Action::SelectCard { .. }));
                }
            } else {
                assert_eq!(
                    e.fixture_game_mut()
                        .state
                        .zones
                        .zone_objects(ZoneType::Graveyard, PlayerId(1))
                        .len(),
                    n
                );
                rows.push(("deaths".into(), e));
            }
        }
        "mkm-laundry" => {
            rows.push(("priority".into(), root.fork().unwrap()));
            let visible = settle(follow(root, &[("activate", 0)]));
            assert_eq!(visible.current_agent_index().unwrap(), 0);
            let obs = visible.observation_for_player(0).unwrap();
            assert_eq!(
                obs.opponent_permanents
                    .iter()
                    .filter(|p| p.characteristics.name.is_empty() && p.registry_key >= 0)
                    .count(),
                n
            );
            rows.push(("visible".into(), visible));
        }
        "mkm-turnup-triggers" => {
            let mut e = root.fork().unwrap();
            rows.push(("turn-up".into(), e.fork().unwrap()));
            choose(&mut e, |a| matches!(a, Action::TurnFaceUp { .. }));
            rows.push(("triggers".into(), e));
        }
        "mkm-rakdos" => {
            let trigger = until(root.fork().unwrap(), "end step", |e| {
                let g = e.fixture_game_mut();
                g.state.stack_objects.len() == 1 && g.state.priority.consecutive_passes == 1
            });
            let mut e = follow(&trigger, &[("resolve", 0)]);
            rows.push(("resolution".into(), trigger));
            for i in 0..2 {
                rows.push((format!("payment-{i}"), e.fork().unwrap()));
                choose(&mut e, |a| matches!(a, Action::SelectCard { .. }));
            }
            assert_eq!(
                e.fixture_game_mut()
                    .state
                    .zones
                    .zone_objects(ZoneType::Graveyard, PlayerId(1))
                    .len(),
                2
            );
        }
        "mkm-incinerator" | "mkm-incinerator-auto" => {
            let attack = combat(root, false).unwrap();
            let trigger = before_resolution(follow(&attack, &[("attack", 0)]), false);
            rows.push(("resolution".into(), trigger.fork().unwrap()));
            let mut x = advance_to(trigger, ActionSpaceKind::Modal);
            let max = (6 * n).min(u8::MAX as usize);
            assert_eq!(actions(&mut x).len(), max + 2);
            if r.state == "mkm-incinerator-auto" {
                rows.push(("x".into(), x));
                return rows;
            }
            rows.push(("x".into(), x.fork().unwrap()));
            choose(
                &mut x,
                |a| matches!(a, Action::ChooseMode {mode,..} if *mode == max),
            );
            assert!(actions(&mut x)
                .iter()
                .any(|a| matches!(a, Action::SelectCard { .. })));
            rows.push(("evidence".into(), x));
        }
        "mkm-izoni" => {
            rows.push(("priority".into(), root.fork().unwrap()));
            if n >= 4 {
                let mut e = follow(root, &[("activate", 0)]);
                // At four tokens the final pick is forced.
                for i in 0..4.min(n - 1) {
                    assert_eq!(
                        actions(&mut e)
                            .iter()
                            .filter(|a| matches!(a, Action::SelectCard { .. }))
                            .count(),
                        n - i
                    );
                    rows.push((format!("pick-{i}"), e.fork().unwrap()));
                    choose(&mut e, |a| matches!(a, Action::SelectCard { .. }));
                }
            }
        }
        "mkm-glint" => {
            let cast = before_resolution(follow(root, &[("cast", 0)]), false);
            rows.push(("resolution".into(), cast.fork().unwrap()));
            let mut targets = advance_to(cast, ActionSpaceKind::ChooseTarget);
            for i in 0..3.min(n + 1) {
                rows.push((format!("target-{i}"), targets.fork().unwrap()));
                choose(&mut targets, |a| matches!(a, Action::ChooseTarget { .. }));
            }
        }
        "mkm-scapegoat" => {
            let goat = settle(follow(root, &[("cast", 0)]));
            let mut song = follow(&goat, &[("cast", 0)]);
            choose(
                &mut song,
                |a| matches!(a, Action::ChooseMode {mode,..} if *mode == n),
            );
            let cast = before_resolution(song, false);
            rows.push(("resolution".into(), cast.fork().unwrap()));
            let mut pick = advance_to(cast, ActionSpaceKind::LookAndSelect);
            assert_eq!(
                actions(&mut pick)
                    .iter()
                    .filter(|a| matches!(a, Action::SelectCard { .. }))
                    .count(),
                n
            );
            rows.push(("suspect".into(), pick));
        }
        "mkm-unraveler" | "mkm-etrata" => {
            let mut e = root.fork().unwrap();
            let kind = if r.state == "mkm-etrata" {
                "activate"
            } else {
                "cast"
            };
            assert_eq!(e.current_agent_index().unwrap(), 0);
            assert!(super::first_action(&mut e, kind).is_some());
            rows.push(("priority".into(), e));
        }
        "mkm-anzrag" => {
            let forced = settle(follow(root, &[("activate", 0)]));
            let mut block = combat(&forced, true).unwrap();
            rows.push(("block".into(), block.fork().unwrap()));
            choose(&mut block, |a| {
                matches!(
                    a,
                    Action::DeclareBlocker {
                        attacker: Some(_),
                        ..
                    }
                )
            });
            while block.action_space_kind() == Some(ActionSpaceKind::DeclareBlocker) {
                choose(&mut block, |a| {
                    matches!(a, Action::DeclareBlocker { attacker: None, .. })
                });
            }
            let trigger = before_resolution(block, false);
            let attack = advance_to(trigger.fork().unwrap(), ActionSpaceKind::DeclareAttacker);
            let extra = combat(&attack, true).unwrap();
            rows.push(("resolution".into(), trigger));
            rows.push(("extra-block".into(), extra));
        }
        "mkm-vindicator" | "mkm-falcon" | "mkm-warden" => {
            let mut e = root.fork().unwrap();
            choose(&mut e, |a| {
                matches!(
                    a,
                    Action::CastSpell {
                        profile: SpellProfile::FaceDown,
                        ..
                    }
                )
            });
            e = settle(e);
            rows.push(("turn-up".into(), e.fork().unwrap()));
            choose(&mut e, |a| matches!(a, Action::TurnFaceUp { .. }));
            if r.state == "mkm-warden" {
                rows.push(("after".into(), e));
                return rows;
            }
            if r.state == "mkm-vindicator" {
                assert_eq!(actions(&mut e).len(), n + 1);
                rows.push(("x".into(), e.fork().unwrap()));
                choose(
                    &mut e,
                    |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == n),
                );
            }
            for i in 0..n {
                if i == 0 || i == n / 2 {
                    rows.push((
                        if i == 0 { "first" } else { "middle" }.into(),
                        e.fork().unwrap(),
                    ));
                }
                choose(&mut e, |a| {
                    matches!(
                        a,
                        Action::ChooseTarget {
                            target: super::Target::Permanent(_),
                            ..
                        }
                    )
                });
            }
            if r.state == "mkm-falcon" {
                choose(&mut e, |a| matches!(a, Action::Decline { .. }));
            }
            let resolution = before_resolution(e, false);
            let mut after = settle(resolution.fork().unwrap());
            if r.state == "mkm-falcon" {
                assert_eq!(
                    after
                        .fixture_game_mut()
                        .state
                        .zones
                        .zone_objects(ZoneType::Hand, PlayerId(0))
                        .len(),
                    n
                );
            }
            rows.push(("resolution".into(), resolution));
            rows.push(("after".into(), after));
        }
        "mkm-garden" => {
            let mut e = root.fork().unwrap();
            assert!(super::first_action(&mut e, "cast").is_some());
            rows.push(("priority".into(), e));
        }
        "mkm-cases" => {
            rows.push(("priority".into(), root.fork().unwrap()));
            rows.push(("extra-land".into(), follow(root, &[("land", 0)])));
            let pass = before_resolution(follow(root, &[("cast", 0)]), false);
            let mut tokens = settle(pass.fork().unwrap());
            assert_eq!(
                tokens
                    .fixture_game_mut()
                    .state
                    .zones
                    .battlefield_objects(PlayerId(0))
                    .len(),
                3 * n + 2
            );
            rows.push(("resolve-batch".into(), pass));
            rows.push(("tokens".into(), tokens));
        }
        "mkm-justice" => {
            let mut e = root.fork().unwrap();
            hob::choose_named(&mut e, "Lantern of the Lost");
            let pass = before_resolution(e, false);
            let targets = advance_to(
                follow(&pass, &[("resolve", 0)]),
                ActionSpaceKind::ChooseTarget,
            );
            let mut cards = until(targets.fork().unwrap(), "Kaya copy selection", |e| {
                actions(e)
                    .iter()
                    .any(|a| matches!(a, Action::SelectCard { .. }))
            });
            assert_eq!(
                actions(&mut cards)
                    .iter()
                    .filter(|a| matches!(a, Action::SelectCard { .. }))
                    .count(),
                n
            );
            let mut copied = cards.fork().unwrap();
            super::msh::choose(&mut copied, |a| matches!(a, Action::SelectCard { .. }));
            rows.push(("copied".into(), settle(copied)));
            rows.push(("resolution".into(), pass));
            rows.push(("targets".into(), targets));
            rows.push(("copy".into(), cards));
        }
        "mkm-masks" => {
            let mut e = root.fork().unwrap();
            super::msh_connive::cast(&mut e, "Crash Through");
            let mut attack = combat(&settle(e), false).unwrap();
            for _ in 0..=n {
                attack = follow(&attack, &[("attack", 0)]);
            }
            let damage = until(attack, "combat damage", |e| {
                let state = &e.fixture_game_mut().state;
                state.turn.current_step_kind() == managym::flow::turn::StepKind::DeclareBlockers
                    && state.priority.consecutive_passes == 1
            });
            let mut end = reach(&damage, "end-step-trigger");
            assert_eq!(
                end.fixture_game_mut()
                    .state
                    .turn
                    .damage_dealt_this_turn
                    .as_ref()
                    .unwrap()
                    .len(),
                n + 2
            );
            rows.push(("damage".into(), damage));
            rows.push(("resolution".into(), before_resolution(end, false)));
        }
        "mkm-expose" | "mkm-officious" | "mkm-robbery" | "mkm-reenact" | "mkm-eliminate" => {
            rows.push(("priority".into(), root.fork().unwrap()));
            let mut cast = follow(root, &[("cast", 0)]);
            match r.state.as_str() {
                "mkm-robbery" => {
                    super::msh::choose(
                        &mut cast,
                        |a| matches!(a, Action::ChooseMode { mode, .. } if *mode == n),
                    );
                }
                "mkm-officious" => {
                    for _ in 0..2 {
                        super::msh::choose(&mut cast, |a| matches!(a, Action::ChooseTarget { .. }));
                    }
                }
                "mkm-reenact" => {
                    assert_eq!(
                        cast.action_space_kind(),
                        Some(ActionSpaceKind::ChooseTarget)
                    );
                    rows.push(("targets".into(), cast.fork().unwrap()));
                    let state = &cast.fixture_game_mut().state;
                    let demand = state
                        .zones
                        .zone_objects(ZoneType::Graveyard, PlayerId(0))
                        .iter()
                        .copied()
                        .find(|&id| state[id].name == "Demand Answers")
                        .unwrap();
                    super::msh::choose(
                        &mut cast,
                        |a| matches!(a,Action::ChooseTarget { target: super::Target::GraveyardCard(id),.. } if *id == demand),
                    );
                }
                _ => {}
            }
            let resolution = before_resolution(cast, false);
            let mut after = follow(&resolution, &[("resolve", 0)]);
            rows.push(("resolution".into(), resolution));
            match r.state.as_str() {
                "mkm-expose" => {
                    rows.push(("first".into(), after.fork().unwrap()));
                    for left in (1..=n).rev() {
                        let offers = actions(&mut after);
                        let mut picks = offers
                            .iter()
                            .enumerate()
                            .filter(|(_, a)| matches!(a, Action::SelectCard { .. }));
                        assert_eq!(picks.clone().count(), left);
                        if left == 1 {
                            rows.push(("last".into(), after.fork().unwrap()));
                        }
                        after.step(picks.next().unwrap().0 as i64).unwrap();
                    }
                    after = settle(after);
                }
                "mkm-robbery" => assert_eq!(
                    after
                        .fixture_game_mut()
                        .state
                        .zones
                        .zone_objects(ZoneType::Exile, PlayerId(1))
                        .len(),
                    n
                ),
                "mkm-officious" => {
                    // Interchangeable Clues can share a single activation offer.
                    let state = &after.fixture_game_mut().state;
                    assert_eq!(
                        state
                            .zones
                            .battlefield_objects(PlayerId(0))
                            .iter()
                            .filter(|&&id| state[id].name == "Clue Token")
                            .count(),
                        n
                    );
                }
                "mkm-eliminate" => {
                    assert_eq!(after.fixture_game_mut().state.effects.iter().count(), n)
                }
                _ => {}
            }
            rows.push(("after".into(), after));
        }
        "mkm-branch"
        | "mkm-disguise"
        | "mkm-dress-down"
        | "mkm-codebreaker"
        | "mkm-codebreaker-fixed" => {
            let mut e = root.fork().unwrap();
            for _ in 0..n {
                let i = actions(&mut e)
                    .iter()
                    .position(|a| {
                        matches!(
                            a,
                            Action::CastSpell {
                                profile: SpellProfile::FaceDown,
                                ..
                            }
                        )
                    })
                    .unwrap();
                e.step(i as i64).unwrap();
                e = settle(e);
            }
            if r.state == "mkm-branch" {
                // Keep both expiry classes available after the generic disguise payments.
                e.fixture_game_mut().state.players[0].mana_pool.add(
                    &Mana::parse("RR").with_expiry(managym::state::mana::ManaExpiry::EndOfTurn),
                    None,
                );
                e.scenario_refresh().unwrap();
            }
            if r.state.starts_with("mkm-codebreaker") {
                use managym::state::{
                    cost_modification::{CostModification, CostSubject},
                    predicate::CardPredicate,
                };
                rows.push(("disguise".into(), e.fork().unwrap()));
                let discount = Modification::SpellCost(
                    CostModification::reduce(
                        CostSubject::spells(CardPredicate::default().with(|p| p.face_down = true)),
                        1,
                    )
                    .into(),
                );
                for _ in 0..n {
                    e.fixture_game_mut().apply_continuous(
                        None,
                        PlayerId(0),
                        [Affected::Player(PlayerId(0))],
                        discount.clone(),
                        EffectDuration::EndOfTurn,
                    );
                }
                e.scenario_refresh().unwrap();
            }
            assert_eq!(
                actions(&mut e)
                    .iter()
                    .filter(|a| matches!(a, Action::TurnFaceUp { .. }))
                    .count(),
                if r.state == "mkm-branch" { 2 * n } else { n }
            );
            rows.push(("priority".into(), e));
        }
        "mkm-delve" => {
            rows.push(("priority".into(), root.fork().unwrap()));
            rows.push(("payment".into(), follow(root, &[("cast", 0)])));
        }
        "mkm-tokens" | "mkm-dots" | "mkm-voltstrider" => {
            let mut e = root.fork().unwrap();
            if r.state == "mkm-voltstrider" {
                e = settle(follow(root, &[("activate", 0)]));
            }
            let mut attack = combat(&e, false).unwrap();
            if r.state == "mkm-voltstrider" {
                rows.push((
                    "resolution".into(),
                    before_resolution(follow(&attack, &[("attack", 0)]), false),
                ));
            } else {
                for _ in 0..n {
                    attack = follow(&attack, &[("attack", 0)]);
                }
                if r.state == "mkm-dots" {
                    let mut linked = settle(attack);
                    assert_eq!(linked.fixture_game_mut().state.exile_links.len(), n);
                    rows.push((
                        "resolution".into(),
                        before_resolution(follow(&linked, &[("activate", 0)]), false),
                    ));
                } else {
                    rows.push(("attacking".into(), attack));
                }
            }
        }
        "mkm-maze" => {
            let mut e = follow(root, &[("cast", 0)]);
            let i = actions(&mut e)
                .iter()
                .position(|a| matches!(a, Action::ChooseMode { mode, .. } if *mode == n / 2))
                .unwrap();
            e.step(i as i64).unwrap();
            let targets = advance_to(e, ActionSpaceKind::ChooseTarget);
            rows.push(("targets".into(), targets.fork().unwrap()));
            rows.push(("tapped".into(), settle(targets)));
        }
        "mkm-inheritance" | "mkm-masquerade" => {
            let resolution = before_resolution(follow(root, &[("cast", 0)]), false);
            let after = follow(&resolution, &[("resolve", 0)]);
            rows.push(("resolution".into(), resolution));
            if r.state == "mkm-inheritance" {
                let grants = until(after, "all grants", |e| {
                    e.fixture_game_mut()
                        .state
                        .zones
                        .zone_objects(ZoneType::Exile, PlayerId(0))
                        .len()
                        == 2 * n
                });
                assert_eq!(grants.current_agent_index(), Some(0));
                rows.push(("granted".into(), grants));
            } else {
                rows.push((
                    "targets".into(),
                    advance_to(after, ActionSpaceKind::ChooseTarget),
                ));
            }
        }
        _ => unreachable!(),
    }
    rows
}
