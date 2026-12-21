// setup.rs
// Game construction and initialization.

use rand::{seq::SliceRandom, SeedableRng};
use rand_chacha::ChaCha8Rng;

use crate::{
    agent::action::AgentError,
    cards::{content_pack::default_content_pack, deck_admission::admit_submitted},
    flow::{
        card_capture::{snapshots, CaptureMode, CardCapture},
        game::{Game, GameState, TrackedState},
        priority::PriorityState,
        statistics::Statistics,
        turn::TurnState,
    },
    state::{
        game_object::{Card, CardId, CardVec, IdGenerator, ObjectVec, PermanentVec, PlayerId},
        player::{DecklistDisclosure, GameSetup, Player, SeatStart},
        zone::{ZoneManager, ZoneType},
    },
};

#[cfg(test)]
thread_local! {
    pub(crate) static CONSTRUCTIONS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    pub(crate) static FAIL_CONSTRUCTION: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

impl super::game::SealedPackState {
    fn new(source: std::sync::Arc<crate::state::player::SealedPacks>) -> Result<Self, AgentError> {
        use crate::{cards::content_pack::DefinitionKind, state::player::SealedPacks};
        let content = default_content_pack();
        let validate = |pack: &[String]| {
            if pack.is_empty() {
                return Err(AgentError("empty sealed pack or cube pool".into()));
            }
            for name in pack {
                let row = content.definition_id(name).and_then(|id| content.row(id));
                if !row.is_some_and(|row| {
                    row.kind == DefinitionKind::Card
                        && !row.fixture
                        && !row.definition.types.is_conspiracy()
                }) {
                    return Err(AgentError(format!("ineligible sealed pack card {name:?}")));
                }
            }
            Ok(())
        };
        match source.as_ref() {
            SealedPacks::Cube { pool } => validate(pool)?,
            SealedPacks::Packs { seats } => {
                for pack in seats.iter().flatten() {
                    validate(pack)?;
                }
            }
        }
        Ok(Self {
            source,
            opened: [0; 2],
            open: Vec::new(),
            picks: Default::default(),
        })
    }
}

impl Game {
    /// A match on the catalog. Panics when a deck submitted to the world fails
    /// admission; [`crate::agent::env::Env::reset`] checks that first.
    pub fn new(player_configs: impl Into<GameSetup>, seed: u64, skip_trivial: bool) -> Self {
        Self::construct(&player_configs.into(), seed, skip_trivial, None, false)
            .expect("game setup produces an opening decision")
    }

    #[cfg(test)]
    pub(crate) fn new_capturing(
        player_configs: impl Into<GameSetup>,
        seed: u64,
        skip_trivial: bool,
    ) -> Self {
        Self::construct(
            &player_configs.into(),
            seed,
            skip_trivial,
            Some(CaptureMode::Cards),
            false,
        )
        .unwrap()
    }

    pub(crate) fn construct(
        player_configs: &GameSetup,
        seed: u64,
        skip_trivial: bool,
        capture: Option<CaptureMode>,
        statistics: bool,
    ) -> Result<Self, AgentError> {
        #[cfg(test)]
        CONSTRUCTIONS.set(CONSTRUCTIONS.get() + 1);
        admit_submitted(player_configs)
            .unwrap_or_else(|error| panic!("submitted deck is not admitted: {error}"));
        let mut game = Self::undealt(player_configs, seed, skip_trivial)?;

        if !game.begin_companion_selection(capture, statistics) {
            game.deal_opening_hands(capture, statistics)?;
        }
        #[cfg(test)]
        if FAIL_CONSTRUCTION.get() == Some(seed) {
            FAIL_CONSTRUCTION.set(None);
            return Err(AgentError("stalled opening".into()));
        }
        game.tick()?;
        Ok(game)
    }

    pub(super) fn deal_opening_hands(
        &mut self,
        capture: Option<CaptureMode>,
        statistics: bool,
    ) -> Result<(), AgentError> {
        let game = self;
        game.state.turn.turn_number = 0;
        if let Some(format) = game.state.format.clone() {
            for (index, start) in format.seats.iter().enumerate() {
                game.deal_fixed_hand(PlayerId(index), start)?;
            }
            game.advance_opening_actions(Default::default());
        } else {
            for player in [PlayerId(0), PlayerId(1)] {
                // Use the original, eventless opening draw (CR 103.3, 103.5).
                let state = &mut *game.state;
                state
                    .zones
                    .shuffle(ZoneType::Library, player, &mut state.rng);
                for _ in 0..7 {
                    if let Some(object) = state.zones.top(ZoneType::Library, player) {
                        state
                            .zones
                            .place(&state.objects, object, player, ZoneType::Hand);
                    }
                }
            }
        }
        if capture.is_some() || statistics {
            let initial = snapshots(game);
            if statistics {
                game.statistics = Some(Box::new(Statistics::new(&initial, true)));
            }
            game.card_capture =
                capture.map(|mode| Box::new(CardCapture::new(game, initial.clone(), mode)));
            game.capture_originals = Some(std::sync::Arc::new(
                initial.into_iter().map(|card| (card.copy, card)).collect(),
            ));
        }
        Ok(())
    }

    fn deal_fixed_hand(&mut self, player: PlayerId, start: &SeatStart) -> Result<(), AgentError> {
        // Initial placement has no preceding game state or entry events.
        for name in &start.battlefield {
            let object = self
                .state
                .zones
                .zone_objects(ZoneType::Library, player)
                .iter()
                .copied()
                .find(|&id| self.state[id].retained_base().1.name == *name)
                .ok_or_else(|| AgentError(format!("missing starting permanent {name}")))?;
            self.state
                .place_object(object, player, ZoneType::Battlefield);
            self.install_permanent(object, player, Default::default(), 0, false, false);
        }
        for key in &start.tokens {
            if default_content_pack().token_id(key).is_none() {
                return Err(AgentError(format!("unknown starting token {key}")));
            }
            let object = self
                .prepare_token(key, player, None)
                .ok_or_else(|| AgentError(format!("cannot create starting token {key}")))?;
            self.state
                .place_object(object, player, ZoneType::Battlefield);
            self.install_permanent(object, player, Default::default(), 0, false, false);
        }
        while let Some(object) = self.state.zones.top(ZoneType::Library, player) {
            self.state.place_object(object, player, ZoneType::Hand);
        }
        Ok(())
    }

    /// Shared roster allocation before an opening deal or position injection.
    pub(super) fn undealt(
        player_configs: &GameSetup,
        seed: u64,
        skip_trivial: bool,
    ) -> Result<Self, AgentError> {
        let disclosure = player_configs.decklists.resolve(seed);
        let content = default_content_pack();
        assert_eq!(player_configs.len(), 2, "game supports exactly two players");

        let mut id_gen = IdGenerator::default();

        let mut players = [
            Player::new(id_gen.next_id(), 0, player_configs[0].name.clone()),
            Player::new(id_gen.next_id(), 1, player_configs[1].name.clone()),
        ];

        if let Some(format) = &player_configs.format {
            for (player, start) in players.iter_mut().zip(&format.seats) {
                player.starting_life = format.starting_life;
                player.life = player.starting_life;
                for &(kind, count) in &start.counters {
                    player.counters.change(kind, i32::from(count));
                }
            }
        }

        let mut cards = Vec::new();
        let mut objects = ObjectVec::default();
        let mut object_to_permanent = ObjectVec::default();
        let mut zones = ZoneManager::default();

        // Allocate both main decks before either sideboard. Each section and
        // seat has a fixed stream, independent of the other rosters' sizes.
        for sideboard in [false, true] {
            for (seat, config) in player_configs.iter().enumerate() {
                let (counts, roster, stream) = if sideboard {
                    (
                        &config.deck.sideboard,
                        &mut players[seat].sideboard,
                        2 + seat,
                    )
                } else {
                    (&config.deck.main, &mut players[seat].deck, seat)
                };
                let names = counts.iter().flat_map(|(name, &qty)| {
                    assert!(
                        !sideboard || qty > 0,
                        "sideboard count must be positive: {name}"
                    );
                    std::iter::repeat_n(name.as_str(), qty)
                });
                let start = player_configs
                    .format
                    .as_ref()
                    .filter(|_| !sideboard)
                    .map(|format| &format.seats[seat]);
                *roster = allocate_roster(names, disclosure, seed, stream as u64, start, |name| {
                    let object = content
                        .instantiate(name, PlayerId(seat), id_gen.next_id())
                        .unwrap_or_else(|| {
                            let section = if sideboard { "sideboard" } else { "decklist" };
                            panic!("unknown card in {section}: {name}")
                        });
                    if object.types.is_conspiracy() {
                        return Err(AgentError(format!("{name} cannot be in a deck (CR 315.3)")));
                    }
                    let object_id = zones.allocate();
                    cards.push(Card::of(&object));
                    objects.push(object);
                    object_to_permanent.push(None);
                    objects
                        .card_id(object_id)
                        .ok_or_else(|| AgentError(format!("invalid deck entry {name}")))
                })?
                .into();
            }
        }

        for player in [PlayerId(0), PlayerId(1)] {
            for &card in players[player.0].deck.iter() {
                zones.place(&objects, zones.object_of(card), player, ZoneType::Library);
            }
        }

        use super::history_reads::HistoryReads;
        let pool_history_reads = if disclosure.is_open() {
            let mut reads = HistoryReads::default();
            for card in &cards {
                reads.include(HistoryReads::definition(card.definition));
            }
            reads
        } else {
            let closed_order = player_configs.closed_graveyard_order
                || player_configs
                    .sealed_packs
                    .as_deref()
                    .is_some_and(HistoryReads::sealed_cube_reads_graveyard_order);
            HistoryReads::closed(closed_order)
        };

        let pool_has_rooms = !disclosure.is_open()
            || objects
                .iter()
                .any(|object| object.retained_definition().1.is_room_card());
        let pool_morph_or_suspend = !disclosure.is_open()
            || objects.iter().any(|object| {
                let (_, printed) = object.retained_definition();
                printed.may_morph_or_suspend()
            });

        // CR 315.2, 315.6. Keep these physical cards in the initial card
        // prefix, outside the rosters and open-decklist history analysis.
        for (seat, config) in player_configs.iter().enumerate() {
            let owner = PlayerId(seat);
            for item in &config.command {
                let mut card = content
                    .instantiate(&item.name, owner, id_gen.next_id())
                    .filter(|card| card.is_conspiracy_card())
                    .ok_or_else(|| AgentError(format!("unknown conspiracy {}", item.name)))?;
                match (
                    card.keywords.has(crate::state::card::Keyword::HiddenAgenda),
                    &item.chosen_name,
                ) {
                    (true, Some(name)) if content.catalog_name(name).is_some() => {
                        card.set_chosen_value(crate::state::permanent::ValueChoice::CardName(
                            name.clone(),
                        ));
                    }
                    (false, None) if !item.face_down => {}
                    _ => {
                        return Err(AgentError(format!(
                            "invalid starting choice for {}",
                            item.name
                        )))
                    }
                }
                let id = zones.allocate();
                cards.push(Card::of(&card));
                if item.face_down {
                    card.turn_face_down(Default::default());
                }
                objects.push(card);
                object_to_permanent.push(None);
                zones.place(&objects, id, owner, ZoneType::Command);
            }
        }

        Ok(Self {
            pool_history_reads,
            pool_morph_or_suspend,
            pool_has_rooms,
            derived: Default::default(),
            payment_cache: Default::default(),
            staged_announced: Default::default(),
            state: TrackedState::new(GameState {
                procedure: crate::flow::game::GameProcedure::OpeningHands(Default::default()),
                cards: CardVec::new(cards),
                objects,
                permanents: PermanentVec::default(),
                object_to_permanent,
                object_lki: Default::default(),
                spell_lki: Default::default(),
                players,
                disclosure,
                minimum_deck_size: player_configs.minimum_deck_size,
                created_cards: player_configs
                    .sealed_packs
                    .as_ref()
                    .map(|source| {
                        super::game::SealedPackState::new(source.clone()).map(|packs| {
                            Box::new(super::game::CreatedCards {
                                sealed_packs: Some(packs),
                                conjured: None,
                            })
                        })
                    })
                    .transpose()?,
                format: player_configs.format.clone(),
                zones,
                library_order_pins: Default::default(),
                library_top_exposure: None,
                library_top_announcement: None,
                monarch: None,
                turn: TurnState::new(PlayerId(0)),
                priority: PriorityState::default(),
                stack_objects: Vec::new(),
                combat: None,
                events: Default::default(),
                pending_events: Default::default(),
                observation_events: Default::default(),
                pending_triggers: Vec::new(),
                trigger_placement: None,
                delayed_triggers: Vec::new(),
                exile_links: Vec::new(),
                madness_fallbacks: None,
                graveyard_static_entries: None,
                object_counters: Default::default(),
                effects: crate::state::effect::EffectRecords::default(),
                cast_permissions: Default::default(),
                suspended_decision: None,
                cast_caller: None,
                trigger_enqueue_counter: 0,
                rng: ChaCha8Rng::seed_from_u64(seed),
                id_gen,
            }),
            policy_history: Default::default(),
            decision_memory: Default::default(),
            decision_memory_enabled: false,
            record_viewer_history: true,
            decision_memory_include_own: false,
            hypothesized_for: Default::default(),
            seen: None,
            skip_trivial,
            mana_floats: player_configs.mana_floats,
            mana_payment: player_configs.mana_payment,
            published_decision: None,
            decision_epoch: 0,
            semantic_object_candidates: Default::default(),
            pending_choice: None,
            skip_trivial_count: 0,
            skipped_priority_passes: 0,
            card_capture: None,
            #[cfg(any(test, feature = "python"))]
            external_trigger_batch: None,
            committed_choices: None,
            statistics: None,
            ability_coverage: None,
            presentation: None,
            public_facts: None,
            capture_drawing: None,
            capture_originals: Default::default(),
        })
    }
}

/// Allocate physical cards in viewer-safe order and return the canonical name
/// order used to deal libraries and offer sideboard choices.
fn allocate_roster<'a>(
    names: impl Iterator<Item = &'a str>,
    disclosure: DecklistDisclosure,
    seed: u64,
    stream: u64,
    start: Option<&SeatStart>,
    mut allocate: impl FnMut(&'a str) -> Result<CardId, AgentError>,
) -> Result<Vec<CardId>, AgentError> {
    if disclosure.is_open() {
        return names.map(allocate).collect();
    }

    let mut copies: Vec<_> = names.enumerate().collect();
    if let Some(start) = start {
        // A card may become public much later. Assign shuffled IDs by
        // submitted slot so replacing a hidden neighbor cannot change the
        // ID revealed on cast. Preserve canonical indices for the deal.
        copies.sort_by_key(|&(_, name)| start.hand_order.iter().position(|card| card == name));
    }
    let mut rng = ChaCha8Rng::seed_from_u64(seed ^ u64::from_be_bytes(*b"cardslot"));
    rng.set_stream(stream);
    copies.shuffle(&mut rng);

    let mut roster = vec![None; copies.len()];
    for (index, name) in copies {
        roster[index] = Some(allocate(name)?);
    }
    Ok(roster
        .into_iter()
        .map(|card| card.expect("every roster entry allocated"))
        .collect())
}
