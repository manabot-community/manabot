//! Retained record names are hashed in three namespaces: rules
//! tokens, card names and combat restrictions. [`record_names`] lists each
//! name and the program token whose embedding it shares, if any (for example,
//! granted `flying` and printed `Keyword::flying`).
//!
//! [`runtime_tokens`] registers symbols supplied by runtime projections,
//! including those aliases. Together with printed [`catalog_tokens`] they
//! form the policy's program vocabulary.

use crate::state::card::{NameFilter, TextSwap};
use crate::state::stack_object::AdditionalCostKind;
use std::{
    collections::{BTreeSet, HashSet},
    sync::LazyLock,
};

use crate::{
    agent::{
        ability_description::{condition_text, predicate_description},
        effect_execution::EXECUTION_TEXT,
        observation::MODIFICATION_NAMES,
    },
    cards::{
        content_pack::default_content_pack,
        tokens::{catalog_tokens, name_value, quality_token, TokenKind},
    },
    flow::turn::PlayerTurnHistory,
    state::{
        card::{CardDefId, Keyword, Restriction, Skipped, SourceQuality},
        mana::Color,
        permanent::CounterKind,
        subtype::subtypes,
    },
};

const POOLED_MANA: &str = "PooledMana";
const WARD: &str = "Ward";
const PLAY_GRANT: &str = "CastPermission::Grant";
const PLAY_GRANT_SOURCE: &str = "CastPermission::GrantSource";
const SPENT_TYPE: &str = "CastPermission::SpentType";

/// Namespace for a retained record name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RecordNamespace {
    Token,
    Name,
    Restriction,
}

impl RecordNamespace {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Token => "token",
            Self::Name => "name",
            Self::Restriction => "restriction",
        }
    }
}

/// One encodable name: `value` is the hash an encoder writes; `token` is the
/// `(kind, value)` learning token card text uses for the same concept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordName {
    pub namespace: RecordNamespace,
    pub name: String,
    pub value: i32,
    pub token: Option<(u16, i32)>,
}

/// A named program token emitted by a runtime projection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeToken {
    pub kind: TokenKind,
    pub name: String,
    pub value: i32,
}

#[derive(Default)]
struct Vocabulary {
    records: Vec<RecordName>,
    runtime: Vec<RuntimeToken>,
    content_names: BTreeSet<String>,
}

impl Vocabulary {
    fn record(&mut self, namespace: RecordNamespace, name: &str, token: Option<(TokenKind, &str)>) {
        let token = token.map(|(kind, name)| {
            let token = runtime_token(kind, name);
            let key = (kind as u16, token.value);
            self.runtime.push(token);
            key
        });
        self.records.push(RecordName {
            namespace,
            name: name.to_owned(),
            value: name_value(name),
            token,
        });
    }

    // A copied or renamed permanent can emit its name both as a fact id
    // and as text in a last-known characteristics program.
    fn content_name(&mut self, name: &str) {
        if self.content_names.insert(name.to_owned()) {
            self.record(RecordNamespace::Name, name, None);
            self.runtime.push(runtime_token(TokenKind::Text, name));
        }
    }

    fn variant(&mut self, name: &str) {
        self.record(
            RecordNamespace::Token,
            name,
            Some((TokenKind::Variant, name)),
        );
    }
}

fn runtime_token(kind: TokenKind, name: &str) -> RuntimeToken {
    RuntimeToken {
        kind,
        name: name.to_owned(),
        value: name_value(name),
    }
}

/// Hashed names in fact and shared-effect rows, sorted by namespace and name.
pub fn record_names() -> Vec<RecordName> {
    VOCABULARY.records.clone()
}

/// Runtime program symbols, including record aliases, sorted by kind and name.
pub fn runtime_tokens() -> Vec<RuntimeToken> {
    VOCABULARY.runtime.clone()
}

/// Pack card and set names that also had synthetic record keys before 0.3.0.
pub(crate) fn content_names() -> &'static BTreeSet<String> {
    &VOCABULARY.content_names
}

static VOCABULARY: LazyLock<Vocabulary> = LazyLock::new(|| {
    use RecordNamespace::Token;
    let mut out = Vocabulary::default();
    for keyword in Keyword::ALL {
        // Effects name a keyword bare; card text serializes the enum variant.
        let printed = format!("Keyword::{}", keyword.name());
        out.record(Token, keyword.name(), Some((TokenKind::Variant, &printed)));
    }
    for keyword in crate::state::permission::PlayKeyword::ALL {
        out.variant(&format!("PlayKeyword::{keyword:?}"));
    }
    for kind in CounterKind::ALL {
        out.variant(&format!("CounterKind::{}", kind.name()));
    }
    for color in [
        Color::White,
        Color::Blue,
        Color::Black,
        Color::Red,
        Color::Green,
        Color::Colorless,
        Color::Generic,
    ] {
        out.variant(&format!("Color::{color:?}"));
    }
    for name in MODIFICATION_NAMES {
        let record = format!("Modification::{name}");
        if matches!(
            name,
            "EntersWithCounters"
                | "ExileInstead"
                | "GraveyardInstead"
                | "ModifyCounters"
                | "ModifyDamage"
                | "MultiplyTokens"
                | "Skip"
        ) {
            out.record(Token, &record, None);
            continue;
        }
        match Restriction::ALL.iter().find(|kind| kind.name() == name) {
            // The old program and record shared this vector, and the program
            // has a single successor. Other restrictions had separate
            // printed and temporary tokens, which can have different weights.
            Some(Restriction::MustBeBlockedByAllAble) => out.record(
                Token,
                &record,
                Some((TokenKind::Variant, &format!("Restriction::{name}"))),
            ),
            Some(_) => out.record(Token, &record, None),
            None => out.variant(&record),
        }
    }
    for subtype in subtypes() {
        out.record(Token, subtype, Some((TokenKind::Text, subtype)));
    }
    out.record(Token, "CopyEffect", None);
    out.record(Token, POOLED_MANA, None);
    out.variant("StaticAbility::HexproofFrom");
    out.variant("StaticAbility::Landwalk");
    out.variant("StaticAbility::AbilitiesCantTarget");
    out.variant("StaticAbility::CantBeTargetedBy");
    out.variant("StaticAbility::Protection");
    out.variant("ChosenOpponent::Viewer");
    out.variant("ChosenOpponent::OtherPlayer");
    for card_type in crate::state::card::CardType::NONCREATURE {
        out.variant(&format!("CardType::{card_type:?}"));
    }
    for parity in crate::state::permanent::Parity::ALL {
        out.variant(&format!("Parity::{parity:?}"));
    }
    for quality in SourceQuality::ALL {
        let leaf = quality.token_leaf();
        let (kind, name) = quality_token(&leaf);
        out.record(Token, name, Some((kind, name)));
    }
    out.record(Token, WARD, None);
    out.record(Token, PLAY_GRANT, None);
    out.record(Token, PLAY_GRANT_SOURCE, None);
    out.record(Token, SPENT_TYPE, None);
    let pack = default_content_pack();
    for candidate in pack.name_candidates().iter() {
        out.content_name(&candidate.name);
    }
    for (_, definition) in pack.definition_entries() {
        out.content_name(&definition.name);
        let json = serde_json::to_value(definition).expect("serializable definition");
        register_definition_rules(&json, &mut out);
    }
    register_runtime_tokens(&mut out.runtime);
    out.records
        .sort_by(|a, b| (a.namespace, &a.name).cmp(&(b.namespace, &b.name)));
    out.records.dedup();
    out.runtime
        .sort_by(|a, b| (a.kind as u16, &a.name).cmp(&(b.kind as u16, &b.name)));
    out.runtime.dedup();
    out
});

/// Printed and runtime program pairs admitted by a catalog policy.
pub(crate) static PROGRAM_VOCABULARY: LazyLock<HashSet<(u16, i32)>> = LazyLock::new(|| {
    let catalog = catalog_tokens(default_content_pack()).expect("default token catalog");
    catalog
        .token_kind
        .into_iter()
        .zip(catalog.token_value)
        .chain(
            VOCABULARY
                .runtime
                .iter()
                .map(|token| (token.kind as u16, token.value)),
        )
        .collect()
});

/// Distinct missing pairs in diagnostic order. Definition references address
/// catalog rows directly, including rows never referenced by a printed program.
#[doc(hidden)]
pub fn missing_program_tokens(tokens: &[(u16, i32)]) -> BTreeSet<(u16, i32)> {
    let vocabulary = &*PROGRAM_VOCABULARY;
    tokens
        .iter()
        .copied()
        .filter(|&(kind, value)| match TokenKind::of(kind) {
            TokenKind::DefinitionRef => default_content_pack()
                .definition(CardDefId(value as u32))
                .is_none(),
            kind if kind.is_numeric() => false,
            _ => !vocabulary.contains(&(kind, value)),
        })
        .collect()
}

// Each constructor both registers its serialized fields and names an arm of the
// exhaustive match. Rust accepts `Variant { .. }` for all three variant shapes.
macro_rules! witnesses {
    ($out:ident, $ty:ident;
        $($variant:ident $(($($args:tt)*))? $({$($fields:tt)*})?),+ $(,)?
        $(; omit $($omitted:ident),+ $(,)?)?
    ) => {{
        #[deny(unreachable_patterns)]
        let _exhaustive = |value: &$ty| match value {
            $($ty::$variant { .. } => (),)*
            $($($ty::$omitted { .. } => (),)+)?
        };
        $(register_rules::<$ty>($out, &$ty::$variant $(($($args)*))? $({$($fields)*})?);)*
    }};
}

pub(crate) const PLAYER_HISTORY_WITNESS: PlayerTurnHistory = PlayerTurnHistory {
    attacked: true,
    attacked_player_or_planeswalker: true,
    speed_trigger_fired: true,
    permanents_sacrificed: 1,
    land_entered: true,
    cards_drawn: 1,
    bent: 1,
    life_lost: 1,
    life_gains: 1,
    mana_spent_casting: 1,
    life_gained: 1,
    creatures_died: 1,
    nontoken_creatures_died: 1,
    permanents_left: 1,
    nonland_permanents_left: 1,
    warped_this_turn: true,
    loyalty_abilities_activated: 1,
    exhaust_abilities_activated: 1,
    cards_discarded: 1,
    cards_from_library_to_graveyard: 1,
    scried: true,
    surveilled: true,
    searched_library: true,
    noncombat_damage_taken: 1,
    proliferated: true,
    plus_one_counters_put_on_creatures: 1,
    counters_put_on_creatures: 1,
    combat_damage_taken: 1,
    equip_abilities_activated: 1,
    max_attack_batch_power: 1,
    combat_phases: 1,
    end_steps: 1,
    postcombat_mains: 1,
    flipped_coin: true,
    plays_outside_hand: 1,
    plays_from_exile: 1,
    cards_left_graveyard: 1,
    cards_put_into_exile: 1,
    tokens_created: 1,
    dilemmas_faced: 1,
    permanents_returned_to_hand: 1,
    creatures_left: 1,
    creatures_exiled: 1,
    foods_sacrificed: 1,
    artifacts_sacrificed: 1,
    descended: 1,
    face_down_permanents_entered: 1,
    permanents_turned_face_up: 1,
    artifacts_died: 1,
    creature_cards_put_into_graveyard: 1,
    crimes_committed: 1,
};

fn register_runtime_tokens(out: &mut Vec<RuntimeToken>) {
    use crate::state::ability::{Program, TriggerRuleBody};
    for program in [
        Program::Effects(Vec::new()),
        Program::Modes(Default::default()),
    ] {
        register_rules(
            out,
            &TriggerRuleBody {
                intervening_if: Some(Condition::Moved),
                program,
            },
        );
    }
    use crate::{
        agent::{effect_execution::ManaSpent, play_grant::PlayGrantExtension},
        flow::{
            cast_permission::PlayRoute,
            event::GameEvent,
            game::{
                CastAlternative, CastChoiceStep, CastChoices, HarmonizeTap, HybridAnnouncement,
                OfferedMana,
            },
            payment::{CostComponent, Help},
            proposed_event::{CandidateEffect, CounterProvenance, EventBinding, EventCause},
            turn::{AdditionalCombat, Bending},
        },
        state::{
            ability::{
                AbilityOrigin, AbilityTarget, Actor, BoundController, Condition, DamageKind,
                DamageRecipientFilter, DayNight, Effect, EffectValue, EffectiveTrigger,
                HistoryTurn, KeywordAction, LibraryEnd, ObjectClause, ObjectSelector, PaymentCost,
                StackAbilityKind, TargetSpec, TriggerCondition, TriggerSubject, TriggeredAbility,
                TurnCount, Whose,
            },
            binding::ZoneSelection,
            card::{
                ActivatedAbilityDefinition, CardDefId, CardType, DamageRecipient, DamageSource,
                DamageTransform, EntryCopyScope, EntryScope, EntryUnless, GraveyardMover, Keywords,
                LoyaltyCost, PreventionCounterAmount, PreventionCounterRecipient, RedirectTarget,
                ReplacementEffect, ReplacementZone, Restriction, SacrificeCost, SpellProfile,
                StateBasedAction, StaticAbility, StaticScope, TapCost, TransformAction,
                ValueChoiceKind,
            },
            cost_modification::{CostModification, CostSubject},
            effect::{CopyEffect, CopyException, EffectDuration, Modification},
            game_object::PlayerId,
            mana::{
                Mana, ManaClass, ManaCost, ManaExpiry, ManaRestriction, ManaSpending, SpendEffect,
                SpendPredicate, SpendPredicates,
            },
            payment::{How, Toward},
            permanent::{Designation, Parity, ValueChoice},
            permission::{LeaveStack, PlayCost, PlayDuration, PlayFace, PlayTerms},
            predicate::CardPredicate,
            subtype::CreatureTypes,
            zone::ZoneType,
        },
    };

    out.extend(
        EXECUTION_TEXT
            .iter()
            .map(|name| runtime_token(TokenKind::Text, name)),
    );

    let player = PlayerId(0);
    let creature = CardPredicate::creature;
    let lesson = SpendPredicate::Spell(CardPredicate::subtype("Lesson"));
    let predicate = || Box::new(creature());
    let this = ObjectSelector::This;
    let counter = CounterKind::PlusOnePlusOne;
    let toward = Toward::Printed;
    let tap = || TapCost {
        predicate: creature(),
        count: 1,
        another: true,
    };
    let sacrifice = || SacrificeCost {
        count: 2,
        predicate: creature(),
        another: true,
        attached_to_source: false,
        distinct_names: true,
    };
    let activated = || Box::new(ActivatedAbilityDefinition::default());
    let triggered = || Box::new(TriggeredAbility::enters(Vec::new()));
    let static_ability = || Box::new(StaticAbility::CantBeCountered);
    let help = Help {
        waterbend: 1,
        convoke: true,
        tap_creatures: true,
        improvise: true,
        delve: None,
    };
    let hybrid = HybridAnnouncement {
        count: 1,
        mana: [1, 0, 0, 0, 0, 0, 0],
    };
    let mana_class = ManaClass {
        expiry: ManaExpiry::EndOfTurn,
        restriction: Some(ManaRestriction::ExceptNonartifactSpells),
        effect: Some(SpendEffect::CopySpell {
            spell: creature().into(),
        }),
    };

    witnesses!(out, ValueChoice;
        Color(Color::Blue),
        CreatureType("Wizard".into()),
        CardName("Mountain".into()),
        Opponent(player),
        Player(player),
        Number(1),
        Parity(Parity::Odd),
        CardType(CardType::Artifact),
        BasicLandType("Island".into()),
        AnchorWord("Abzan".into());
        // Chosen objects are permanent relations, never an answer value.
        omit Objects
    );
    witnesses!(out, TransformAction;
        CreateEmblem { emblem: "emblem.sephiroth".into() },
        ChooseOpponent,
    );
    witnesses!(out, ValueChoiceKind;
        Color,
        CreatureType,
        LorwynCreatureType,
        CreatureTypes(vec!["Human", "Merfolk", "Goblin"]),
        CardName {
            filter: NameFilter::Nonland
        },
        NoncreatureCardType,
        BasicLandType,
        Opponent,
        Player,
        Number { min: 0, max: 13 },
        LifeToPay,
        PlayerCountersToPay(CounterKind::Energy),
        ColorOrColorless,
        Parity,
        Riot,
        AnchorWord(vec!["Abzan".into()]),
        CardType,
    );
    witnesses!(out, CardType;
        Creature, Instant, Sorcery, Planeswalker, Land, Enchantment, Artifact, Kindred,
        Battle, Conspiracy,
    );
    witnesses!(out, SourceQuality;
        Everything,
        Color(Color::Blue),
        CardType(CardType::Creature),
        ChosenColor,
        ChosenPlayer,
        Player(PlayerId(0)),
        OpponentsOf(PlayerId(0)),
        Subtype("Wizard"),
        Opponents,
        Monocolored,
        NotColor(Color::Green),
        ColoredSpells,
        Multicolored,
    );
    for &quality in SourceQuality::ALL {
        register_rules(out, &quality);
    }
    register_rules(out, &StaticAbility::HexproofFrom(SourceQuality::Everything));
    register_rules(
        out,
        &StaticAbility::AbilitiesCantTarget(SourceQuality::Everything),
    );
    register_rules(
        out,
        &StaticAbility::CantBeTargetedBy {
            quality: SourceQuality::Everything,
            opponents_only: false,
            spells_only: false,
            permanents: None,
        },
    );
    register_rules(out, &StaticAbility::Protection(SourceQuality::Everything));
    register_rules(out, &StaticAbility::Landwalk(CardPredicate::default()));
    register_rules(out, &StaticAbility::Toxic(1));
    register_rules(out, &StaticAbility::Enlist);
    register_rules(out, &StaticAbility::FlashWithCleanupSacrifice);
    register_rules(out, &StaticAbility::GraveyardCardsHaveScavenge);
    register_rules(
        out,
        &ActivatedAbilityDefinition::scavenge(ManaCost::parse("{B}")),
    );
    let mut graveyard_activation =
        CostModification::reduce(CostSubject::activated(CardPredicate::creature()), 1);
    graveyard_activation.activation_zone = Some(ZoneType::Graveyard);
    register_rules(out, &graveyard_activation);
    register_rules(
        out,
        &TriggerCondition::beginning_of(crate::state::ability::TurnStep::Cleanup, Actor::AnyPlayer),
    );
    // The untap question offered for "you may choose not to untap" (CR 502.3).
    register_rules(
        out,
        &[
            Effect::ApplyContinuous {
                affected: ObjectSelector::This,
                modification: Modification::Restriction(Restriction::DoesntUntap),
                duration: EffectDuration::YourNextUntapStep,
            },
            Effect::Untap {
                what: ObjectSelector::This,
            },
        ],
    );
    witnesses!(out, StateBasedAction; ZeroLoyalty, LegendRule, ZeroLife);
    witnesses!(out, EffectDuration;
        EndOfTurn, Indefinite, WhileYouControlSource, UntilYourNextTurn, UntilEndOfYourNextTurn,
        UntilSourceCastFromExile, ControllersNextUntapStep, YourNextUntapStep,
        ControllersNextTurn,
        WhileSourceOnBattlefield, WhileSourceTapped, WhileAffectedHasCounter(counter),
        WhileAffectedTapped,
        WhileAffectedHasDesignation(Designation::Suspected),
        EndOfCombat, WhileYouControlAffected, WhileAttached, WhileRememberedAttached, UntilNextEndStep,
    );
    let two = OfferedMana::new(&ManaCost::parse("{2}")).expect("plain cost");
    witnesses!(out, CastAlternative; PayCountersManaValue(counter), Discard, Free, Permission, Warp, FaceDown, Cost(0), Mana(two), TextSwap(TextSwap::Cleave));
    register_rules::<CastAlternative>(out, &CastAlternative::TextSwap(TextSwap::Overload));
    witnesses!(out, CastChoiceStep; Alternative(0), Additional(0), Casualty(0), Conspire(0));
    witnesses!(out, SpellProfile; Front, Adventure, Omen, BackFace, FaceDown, SplitLeft, SplitRight, Prototype, Swapped(TextSwap::Cleave), SplitFused);
    register_rules::<SpellProfile>(out, &SpellProfile::Swapped(TextSwap::Overload));
    witnesses!(out, ZoneType; Library, Hand, Battlefield, Graveyard, Stack, Exile, Command);
    witnesses!(out, How; Tapped, Sacrificed, Exiled, Discarded, Returned, Beheld, Blighted, Exerted, Chosen, LibraryBottom, CounterRemoved(counter), Unattached, Revealed);
    witnesses!(out, Toward;
        Printed, Waterbend, Crew, Alternative, Convoke, Improvise, Delve, Bargain,
        Forage, Saddle, Station, GraveyardExile, Teamwork, LinkedExile, Casualty, Conspire,
        Harmonize, BeamMeUp, Ninjutsu, Emerge, HandExile, LinkedGraveyardExile,
        TapCreatureForMana, Craft,
    );
    register_rules(
        out,
        &crate::state::ability::LinkedExile::UntilOpponentBecomesMonarch,
    );
    register_rules(
        out,
        &Effect::BecomeMonarch {
            player: crate::state::ability::PlayerSelector::TriggeringController,
        },
    );
    register_rules(
        out,
        &Effect::ChooseRingBearer {
            what: ObjectSelector::Selected,
        },
    );
    register_rules(
        out,
        &Effect::GiveGift {
            to: crate::state::ability::PlayerSelector::EachOpponent,
            gift: crate::state::card::GiftKind::Card,
        },
    );
    register_rules(out, &Effect::Enlist);
    witnesses!(out, Bending; Water, Earth, Fire, Air);
    witnesses!(out, TurnCount;
        LifeGained, LifeLost, LoyaltyActivations, EquipActivations, CardsDiscarded,
        CardsFromLibraryToGraveyard, CreaturesDied, NontokenCreaturesDied, CardsDrawn, PermanentsSacrificed,
        SpellsCast, SpellsCastFromHand, PlusOneCountersPutOnCreatures, CountersPutOnCreatures, DamageTaken, CombatDamageTaken,
        NoncombatDamageTaken, PlaysOutsideHand, PlaysFromExile,
        CardsLeftGraveyard, CardsPutIntoExile, TokensCreated, DilemmasFaced,
        PermanentsReturnedToHand, CreaturesLeft, CreaturesExiled, FoodsSacrificed, ArtifactsSacrificed, Descended,
        FaceDownPermanentsEntered, PermanentsTurnedFaceUp, ArtifactsDied,
        CreatureCardsPutIntoGraveyard, CrimesCommitted, AttackedPlayerOrPlaneswalker,
    );
    witnesses!(out, HistoryTurn; ThisTurn, LastTurn);
    register_rules(
        out,
        &AdditionalCombat {
            attackers: Some(creature().with(|fields| fields.face_down = true)),
            followed_by_main: true,
            after_main: true,
        },
    );
    register_rules(out, &PLAYER_HISTORY_WITNESS);

    witnesses!(out, EventCause; Effect, Cost, TurnAction, StateBasedAction);
    witnesses!(out, ManaExpiry; Step, EndOfCombat, EndOfTurn);
    witnesses!(out, DayNight; Day, Night);
    witnesses!(out, DamageKind; Any, Combat, Noncombat);
    witnesses!(out, KeywordAction;
        Search, Scry, Surveil, Connive, Waterbend, Earthbend, Firebend, Airbend, Discard,
        Proliferate, FaceDilemma, Discover, Investigate, Forage, CollectEvidence, GiveGift, ManifestDread, SolveCase,
    );
    for kind in Restriction::ALL {
        register_rules(out, &kind);
    }

    witnesses!(out, LibraryEnd;
        Top,
        Bottom,
        FromTop(2),
        BottomRandom,
    );
    witnesses!(out, SpendPredicate;
        Spell(CardPredicate::subtype("Lesson")),
        Activated { source: CardPredicate::subtype("Wizard"), equip: false, permanent: false },
        UnlockDoor, TurnFaceUp, TurnCreatureFaceUp,
    );
    register_rules(out, &SpendPredicate::equip());
    let whose = Whose {
        controlled_by: Actor::You,
        owned_by: Actor::Opponent,
    };
    witnesses!(out, StaticScope;
        Matching { whose, predicate: predicate(), another: true },
        This, Attached, AttachedToThis(predicate()), SpellsYouControl(creature()), AllObjects,
        YourCreaturesAndCreatureCards,
        AttackingYou(creature()), AttackingOpponent(creature()), AttackingEnchantedPlayer,
    );
    witnesses!(out, EntryScope;
        This,
        Matching { whose, predicate: predicate() },
        EnchantedPlayer(predicate()),
    );
    witnesses!(out, GraveyardMover;
        This,
        ThisPermanent,
        Matching { whose, predicate: predicate(), include_tokens: true },
    );
    witnesses!(out, EntryCopyScope;
        This(ObjectClause::creature()),
        Matching { whose, predicate: predicate() },
    );
    witnesses!(out, DamageSource;
        Matching { whose, predicate: Some(predicate()) },
        This, Attached, Selected, Target, ; omit Exact,
    );
    witnesses!(out, DamageRecipient;
        This,
        Matching { players: Some(Actor::You), whose, permanents: Some(predicate()), another: true },
    );
    witnesses!(out, BoundController; TargetPlayer, ChosenPlayer, DamagedBySourceInCombat, TriggeringPlayer, AffectedPlayer, TargetClause(0), TargetController);
    witnesses!(out, StackAbilityKind; Activated, Triggered);
    register_rules(
        out,
        &ObjectSelector::target(TargetSpec {
            objects: ObjectClause::any_of(vec![ObjectClause {
                not_cast_from_owners_hand: true,
                ..ObjectClause::spell_matching(creature())
            }]),
            abilities: Some(AbilityTarget {
                controller: Actor::Opponent,
                kind: Some(StackAbilityKind::Triggered),
                source: None,
                loyalty: false,
            }),
            single_target: true,
            ..Default::default()
        }),
    );
    register_rules(out, &ObjectSelector::chosen(creature()));
    for dungeon in crate::state::dungeon::DungeonId::ALL {
        register_rules(out, &Effect::EnterRoom { dungeon, room: 0 });
    }
    register_rules(
        out,
        &Effect::WhenYouDo {
            per_created_token: Some("token.soldier".into()),
            intervening_if: Some(Box::new(Condition::Always)),
            x: None,
            program: vec![Effect::gain_life(1)].into(),
        },
    );
    register_rules(
        out,
        &ObjectSelector::each_controlled_by(BoundController::TargetPlayer, creature()),
    );
    witnesses!(out, ManaRestriction;
        Only(SpendPredicates::new(BTreeSet::from([lesson]))),
        ExceptNonartifactSpells,
        ExceptSpellsFromHand,
        OnlySpellsFrom(ZoneType::Exile),
        OnlySpellsOutsideHand,
        CannotPayGeneric,
    );
    witnesses!(out, SpendEffect;
        CreatureEntersWithPlusOneCounter {
            without_subtype: "Human".into(),
        },
        SpellGainsKeyword {
            spell: creature().into(), keyword: Keyword::Haste,
        },
        CopySpell { spell: creature().into() },
        SpellCantBeCountered,
    );
    witnesses!(out, DamageRecipientFilter;
        Player(Actor::You),
        PlayerOrPlaneswalker(Actor::You),
        This,
        Any,
        Permanent(Box::new(TriggerSubject::This)),
        EnchantedPlayer,
        OnlyTargetPermanent(Box::new(TriggerSubject::This)),
    );
    witnesses!(out, PreventionCounterRecipient; DamagedPermanent, PreventionSource);
    witnesses!(out, PreventionCounterAmount; ThatMany, Fixed(1));
    witnesses!(out, DamageTransform;
        Double,
        Triple,
        AtLeast(Box::new(EffectValue::Fixed(1))),
        Add(Box::new(EffectValue::Fixed(1))),
        Prevent(1),
        PreventAll,
        RedirectToSource,
        PreventAndRemoveCounters { kind: counter, then: vec![] },
        HealPriorDamage,
        PreventAndAddCounters {
            kind: counter,
            recipient: PreventionCounterRecipient::DamagedPermanent,
            amount: PreventionCounterAmount::ThatMany,
        },
        RedirectToAttached,
        PreventNext { then: vec![] },
        PreventNextAmount(1),
        PreventAndRetaliate,
        PreventAndMill { who: Actor::Opponent },
        ReplaceWithCounters(counter),
        RedirectNext { amount: 1, to: RedirectTarget::Selected },
    );
    witnesses!(out, RedirectTarget; Selected, ; omit Exact, ExactPlayer);
    witnesses!(out, PlayDuration;
        ThisTurn, ThroughYourNextTurn, UntilYourNextEndStep, UntilYourNextTurn, WhileInZone, UntilAnotherExiledWithSource,
        WhileControllingSource, WhileSourceOnBattlefield, WhileSourceFunctions, WhileInExileAfterThisTurn,
    );
    witnesses!(out, PlayFace; Any, FrontOnly, TransformedBack, AdventureOnly, BestowOnly);
    witnesses!(out, PlayCost;
        Normal, OwnManaCost, WithoutPayingManaCost, Mana(ManaCost::parse("{1}")),
        Sneak(Some(ManaCost::parse("{1}"))), WaterbendManaValue, Foretell, PayLifeManaValue, PayCountersManaValue(counter), Discard,
        BeamMeUp(ManaCost::parse("{1}")), GrantedBeamMeUp,
        Miracle(ManaCost::parse("{1}")),
    );
    witnesses!(out, LeaveStack; Normal, Exile, ExileInsteadOfGraveyard, BottomOfLibraryInsteadOfGraveyard);
    register_rules(out, &CandidateEffect::AdventureExile);
    register_rules(out, &CandidateEffect::ReboundExile);
    register_rules(out, &CandidateEffect::BuybackHand);
    register_rules(out, &CandidateEffect::MadnessExile);
    register_rules(out, &CandidateEffect::Dredge(3));
    register_rules(out, &CandidateEffect::DamageLifeFloor);
    witnesses!(out, ManaSpending; AnyColor, AnyType);
    witnesses!(out, CreatureTypes;
        Listed(vec!["Wizard".into()]),
        All,
    );
    witnesses!(out, LoyaltyCost;
        Fixed(1),
        MinusX,
    );

    witnesses!(out, EventBinding;
        None,
        CountersPut,
        CountersMoved,
        ThisWay,
        Surveil,
        Connive,
        Explore,
        Countered { by: None, exiled: Vec::new() },
        Destroyed,
        OwnSacrifices,
        LifeLost,
        LifeExchange { player: PlayerId(0) },
        Damage { result: Some(1) },
        Deaths,
        Combat,
        Shuffle { players: vec![player] },
        Monstrosity { permanents: Vec::new(), amount: 1 },
        Bending { player, kind: Bending::Earth },
        Created { attacking: true },
        Amass,
        ExileLinked {
            actor: player,
            grantee: PlayerId(1),
            source: None,
            until: PlayDuration::WhileControllingSource,
            terms: Box::new(PlayTerms {
                predicate: creature(),
                max_mana_value: Some(EffectValue::Fixed(1)),
                play_lands: true,
                face: PlayFace::FrontOnly,
                own_turn_only: true,
                flash: true,
                condition: Some(Condition::YourTurn),
                cost: PlayCost::WaterbendManaValue,
                additional_costs: vec![PaymentCost::Life(1)],
                spending: Some(ManaSpending::AnyType),
                leave_stack: LeaveStack::Exile,
                enters_with: Some(CounterKind::Finality),
                one_of: true,
                group_limit: Some(2),
                cost_increase: Some(ManaCost::parse("{1}")),
                lands_enter_tapped: true,
                warped: true,
                sorcery_only: true,
                entry_modifications: vec![Modification::CantDraw],
            }),
        },
        Milled,
        Draw { owed: [(player, 1)].into(), start: [0, 1], applied: vec![] },
        // Projection writes these bindings as labels and visible joins.
        ; omit Moved, Exploit,
    );
    witnesses!(out, CostComponent;
        TapPower { power: 4, toward, selected: vec![] },
        SacrificePower { power: 12 },
        ExileTotalManaValue { predicate: Box::new(creature()), another: true, owed: 3 },
        Tap(tap(), toward),
        Discard,
        AnyOf(vec![vec![CostComponent::Life(1)]]),
        Exile { what: this.clone(), linked: true },
        Behold { predicate: predicate(), remaining: 1, exile: false, creature_type: None },
        BeholdChosenType { predicate: predicate(), count: 1, scope: None },
        Choose(Box::new(ObjectClause::creature_you_control())),
        Unattach(predicate()),
        DiscardAtRandom,
        DiscardHand,
        RevealChosen,
        Blight(1),
        Reveal(predicate()),
        DiscardMatching(predicate()),
        Sacrifice(sacrifice(), toward),
        ReturnToHand(sacrifice(), toward),
        Forage { exiled: 1 },
        GetCounters(counter, 1),
        RemovePlayerCounters(counter, 1),
        ExileFromGraveyard { predicate: creature(), remaining: 1 },
        ExileFromGraveyardSymbols {
            predicate: creature(),
            color: Color::Black,
            min_symbols: 15,
            symbols: 1,
        },
        CollectEvidence { min_value: 6, value: 2, linked: false },
        ExileFromGraveyardCardTypes { predicate: creature(), min_types: 4, types: Default::default() },
        Craft { predicate: creature(), min: 1, slots: vec![creature()], chosen: 1 },
        Mana { cost: ManaCost::parse("{1}"), help },
        RemoveCounters {
            from: this.clone(),
            kind: Some(counter),
            remaining: 1,
            choosing_from: None,
        },
        Life(1),
        OpponentGainsLife(3),
        AddCounters(counter, 1),
        Source(How::Tapped),
        // Announced payment renders its own projection and joins.
        ; omit ExileFromHand, TapPays, RemoveSourceCounters, Loyalty,
            Grantor, LifeForMana,
    );
    witnesses!(out, EntryUnless;
        Condition(Condition::YourTurn),
        Pay(PaymentCost::Life(1)),
        PayOrCondition { cost: PaymentCost::Reveal(creature()), condition: Condition::YourTurn },
    );
    witnesses!(out, PaymentCost;
        Mana(ManaCost::parse("{1}{B/P}")),
        Waterbend { generic: 1, x: 1 },
        Life(1),
        OpponentGainsLife(3),
        GetCounters { kind: counter, count: 1 },
        LifeValue(Box::new(EffectValue::Fixed(1))),
        RemoveCountersValue { from: ObjectSelector::This, kind: counter, count: Box::new(EffectValue::Fixed(1)) },
        ObjectManaCost { of: ObjectSelector::Moved, reduce_generic: 2 },
        Discard,
        DiscardMatching(predicate()),
        Reveal(creature()),
        ExileFromHand(predicate()),
        ExileFromHandManaValueX(predicate()),
        Unattach(predicate()),
        Forage,
        All(vec![PaymentCost::Life(1)]),
        AnyOf(vec![PaymentCost::Life(1)]),
        Sacrifice(sacrifice()),
        SacrificeX(sacrifice()),
        SacrificeManaValueX(sacrifice()),
        SacrificePowerX(sacrifice()),
        TapX(tap()),
        ExileFromGraveyardX { predicate: creature() },
        DiscardX,
        ReturnToHand(sacrifice()),
        RemoveCounters { from: this.clone(), kind: Some(counter), count: 1 },
        RemoveCountersX { from: this.clone(), kind: counter },
        Exile { what: this.clone(), linked: true },
        Behold { predicate: creature(), count: 1, exile: false },
        Choose(Box::new(ObjectClause::creature_you_control())),
        DiscardAtRandom,
        DiscardHand,
        RevealChosen,
        Blight(1),
        BlightX {
            max: Box::new(EffectValue::Fixed(1)),
        },
        BeholdChosenType {
            predicate: creature(),
            count: 2,
        },
        Object { what: this, how: How::Tapped },
        Tap(tap(), toward),
        TapPower { power: 4, toward },
        SacrificePower { power: 12 },
        AddCounters { kind: counter, count: 1 },
        Loyalty(LoyaltyCost::MinusX),
        ExileFromGraveyard { predicate: creature(), count: 1 },
        ExileFromGraveyardSymbols { predicate: creature(), color: Color::Black, min_symbols: 15 },
        CollectEvidence(6),
        CollectEvidenceLinked(6),
        CollectEvidenceValue(Box::new(EffectValue::Fixed(1))),
        CollectEvidenceX,
        ExileTotalManaValueX { predicate: creature(), another: true },
        ExileTotalManaValue { predicate: creature(), another: true, total: 3 },
        ExileFromGraveyardCardTypes { predicate: creature(), min_types: 4 },
        Craft { predicate: creature(), min: 1, slots: vec![creature()] },
        GenericMana(Box::new(EffectValue::Fixed(1))),
    );
    register_rules(
        out,
        &ManaCost::parse("{B/P}{U}").spent_as(ManaSpending::AnyColor),
    );
    witnesses!(out, CopyException;
        AddSubtypes(vec!["Wizard".into()]),
        SetCreatureTypes(vec!["Wizard".into()]),
        AddTypes(vec![CardType::Creature]),
        SetTypes { types: vec![CardType::Creature], subtypes: vec!["Wizard".into()] },
        SetColors(Default::default()),
        BecomeCreature,
        GrantActivated(activated()),
        GrantTriggered(triggered()),
        GrantStatic(static_ability()),
        GrantStaticIfAbsent(static_ability()),
        Nonlegendary,
        NoManaCost,
        SetName("Absorbing Man".into()),
        Legendary,
        AddKeywords(Keywords::of(&[Keyword::Haste])),
        SetBasePt { power: Some(1), toughness: Some(1) },
        SetLoyalty(3),
        AddColors(Default::default()),
    );
    witnesses!(out, Modification;
        SetName("Mountain".into()),
        AddTypes(vec![CardType::Creature]),
        RemoveTypes(vec![CardType::Creature]),
        SetTypes { types: vec![CardType::Creature], subtypes: vec!["Wizard".into()] },
        SetColors(Default::default()),
        AddColors(Default::default()),
        SetChosenColor,
        AddChosenColor,
        AddChosenCreatureType,
        SetBasicLandType("Swamp".into()),
        SetChosenBasicLandType,
        GrantEmbalm,
        TriggersAdditionalTime,
        NoManaCost,
        GrantActivated(activated()),
        GrantTriggered(triggered()),
        GrantStatic(static_ability()),
        AttackRequirement(Box::new(crate::state::effect::RequiredDefender::Player(crate::state::ability::PlayerSelector::ChosenPlayer))),
        BlockRequirement(Box::new(crate::state::effect::RequiredAttacker::Object(ObjectSelector::Moved))),
        SetEnchant(Box::new(crate::state::effect::EnchantCreature::Selected(ObjectSelector::Moved))),
        LoyaltyAtInstantSpeed(predicate()),
        CantCast(predicate()),
        CantActivate(predicate()),
        CantDrawMoreThan(1),
        ExtraLoyaltyActivations(2),
        LoyaltyActivationsPerTurn { planeswalkers: predicate(), count: 2 },
        AttackTax(ManaCost::parse("{2}")),
        OpponentEffectsCantCauseDiscard,
        OpponentEffectsCantCauseSacrifice,
        CantCastMoreThan { spells: predicate(), each_turn: 1 },
        CantCastMoreThanAdditional { spells: predicate(), count: 1 },
        SpendAnyManaToCast(predicate()),
        SpendAnyColorToCast(predicate()),
        SpendAnyColorToActivate(predicate()),
        SpellCost(CostModification::increase(CostSubject::spells(creature()), 1).into()),
        NextSpellCost(CostModification::reduce(CostSubject::spells(creature()), 1).into()),
        Restriction(Restriction::CantBeBlocked),
        Replacement(Box::new(ReplacementEffect::ModifyDamage {
            source: DamageSource::This,
            recipient: DamageRecipient::This,
            kind: DamageKind::Combat,
            transform: DamageTransform::Prevent(1),
        })),
        // Other modifications are projected as fact rows or their own fields.
        ; omit Copy, StateBasedActionDoesntApply, SetCreatureTypes, SwitchPt, AddSubtypes,
            BecomeCreature, Nonlegendary, Legendary, AddKeywords, LoseAllAbilities, LoseNonManaAbilities,
            Firebending, SetBasePt, SetLoyalty, ModifyPt, Saddled, LoseKeywords,
            KeepUnspentMana,
            MaxHandSize, DamageCantBePrevented, SourcesDamageCantBePrevented, NothingCanBeCountered, EachCreatureAttacksAndAvoidsController,
            CreaturesAttackEachCombat,
            AdditionalLandPlay,
            UnlimitedLandPlays,
            NextCreatureCastFlash, NextSpellFree, NextSpellHasStorm, CreatureRule, BlockRestriction,
            LifeTotalCantChange, PayLifeToAddMana, ExileLibraryInsteadOfPayLife,
            CantActivatePowerUp, CantGainLife, CantDraw, CastOnlyFromHand, CantPlayFromHand, CastOnlyAsSorcery, CantCastOrActivateNonmana, CantCastOrActivate, HandRevealed,
            FirstCoinFlipWins, ReuseExhaustOnceEachTurn, ExtraPowerUpActivation, ExtraBoastActivation,
            SeesOpponentsHands, LookAtOpponentFaceDownCreatures, ControlledWhileSearchingLibrary, SearchedCardsExiled, PayLifeForMana,
            CantLoseAndOpponentsCantWin, DamageLifeFloor,
            LoseLandTypes, Hexproof, Control,
            HasAbilitiesOfSource, AllCreatureTypes,
    );
    use crate::state::card::TokenReplacement;
    witnesses!(out, ReplacementEffect;
        ActiveIf {
            active_if: Condition::HasMaxSpeed,
            effect: Box::new(ReplacementEffect::EntersPrepared),
        },
        AsEntersChoose {
            kind: ValueChoiceKind::Color, look_at_opponent_hand: true,
        },
        AsEntersMove {
            what: ObjectClause::creature(),
            how: How::Sacrificed,
            max: Some(EffectValue::X),
            counters_per_object: Some((CounterKind::PlusOnePlusOne, 3)),
        },
        EnterOrZone { cost: PaymentCost::Life(1), otherwise: ZoneType::Graveyard },
        AsEntersPutCounter { on: ObjectClause::default(), kind: CounterKind::Phylactery },
        AsEntersCreateEmblem { emblem: "emblem.tibalt_cosmic_impostor".into() },
        ExileIfWouldDie {
            whose,
            damaged_by: Actor::You,
            predicate: creature(),
            then: vec![Effect::gain_life(1)],
            linked: true,
            gain_life: 2,
        },
        GraveyardInstead { what: GraveyardMover::This, to: ReplacementZone::Exile, counter: None, linked: false },
        ExileInstead,
        EnterZoneInstead { on: EntryScope::This, unless_cast: true, to: ZoneType::Exile },
        ExileOnResolve { counter: Some(CounterKind::Dream), yours: false, returns: false, plotted: true },
        DiscardedInstead { by: Actor::You, to: ZoneType::Exile, yours: false, optional: false },
        EntersPrepared,
        DrawInstead { who: Actor::You, except_first_in_draw_step: true, effects: vec![] },
        ConniveInstead { whose, predicate: creature(), effects: vec![] },
        ExploreInstead { whose, predicate: creature(), effects: vec![] },
        ModifyLifeGain { who: Actor::You, multiplier: 1, additional: 1 },
        ModifyLifeLoss { who: Actor::Opponent, multiplier: 2, additional: 0 },
        ModifyMill { who: Actor::Opponent, multiplier: 1, additional: 4 },
        ModifyDraw { who: Actor::You, additional: 1 },
        Skip {
            who: Actor::Opponent,
            what: Skipped::ExtraTurn,
            optional: true,
            then: vec![Effect::draw_cards(1.into())],
        },
        ModifyDamage {
            source: DamageSource::This,
            recipient: DamageRecipient::This,
            kind: DamageKind::Combat,
            transform: DamageTransform::Prevent(1),
        },
        EntersTapped { on: EntryScope::This },
        EntersAttacking { on: EntryScope::This },
        EntersUntapped { on: EntryScope::This },
        Riot { on: EntryScope::This },
        EntersTappedUnless(EntryUnless::Condition(Condition::YourTurn)),
        EntersWithCounters {
            tapped_if: None,
            on: EntryScope::This, kind: counter, count: EffectValue::Fixed(1), condition: Some(Condition::YourTurn),
         extra_counters: Vec::new(), },
        UnspentManaBecomesRed,
        MultiplyTappedMana { who: Actor::You, predicate: creature(), multiplier: 3 },
        AsTransforms(TransformAction::CreateEmblem { emblem: "emblem.sephiroth".into() }),
        TurnedFaceUpWithCounters { kind: counter, count: EffectValue::Fixed(4) },
        ModifyCounters {
            controlled_by: managym_state::ability::Actor::You,
            effects_only: true, kind: Some(counter), predicate: creature(), multiplier: 2, additional: 1, divisor: 1, who: Actor::AnyPlayer, players: false
        },
        MultiplyTokens { controlled_by: Actor::You, predicate: creature(), multiplier: 2 },
        Regenerate,
        ShieldDestruction,
        DestroyInstead { whose, predicate: Box::new(creature()), another: true, remove: CounterKind::PlusOnePlusOne },
        AddTokens { predicate: creature(), token: "token.spirit".into(), count: 1, per_token: true },
        ReplaceTokenCreation {
            predicate: creature(),
            with: TokenReplacement::Token("token.spirit".into()),
            optional: false,
        },
        EntersAsCopy {
            tapped: false,
            on: EntryCopyScope::This(ObjectClause::creature()),
            exceptions: vec![CopyException::Nonlegendary],
            additional_counters: Some((counter, EffectValue::Fixed(1))),
            copied_counters: false,
            then: Vec::new(),
        },
    );
    register_rules(
        out,
        &ReplacementEffect::ReplaceTokenCreation {
            predicate: creature(),
            with: TokenReplacement::CopyOfAttached,
            optional: true,
        },
    );
    register_rules(
        out,
        &ReplacementEffect::ReplaceTokenCreation {
            predicate: creature(),
            with: TokenReplacement::Each(vec!["token.clue".into(), "token.food".into()]),
            optional: false,
        },
    );

    register_rules(out, &CastChoices::default());
    register_rules(
        out,
        &CastChoices {
            harmonize: HarmonizeTap::Declined,
            emerge: None,
            leave_stack: LeaveStack::ExileInsteadOfGraveyard,
            profile: SpellProfile::Omen,
            // Projection clears the route; this retains the original route keys.
            route: Some(PlayRoute::Hand),
            limited_route: true,
            flash_cleanup_sacrifice: true,
            from_prepared: true,
            count_announced: true,
            alternative: Some(CastAlternative::Cost(1)),
            x: 1,
            announced_costs: {
                use crate::state::stack_object::{
                    AnnouncedCost, AnnouncedCosts, AnnouncedPrintedCost::*,
                };
                let mut costs = AnnouncedCosts::NONE;
                for (slot, kind) in [
                    Kicker,
                    Optional,
                    Bargain,
                    Gift(crate::state::card::GiftKind::Treasure),
                    FlashSurcharge,
                    Replicate,
                    Entwine,
                    Gift(crate::state::card::GiftKind::Card),
                    Gift(crate::state::card::GiftKind::TappedFish),
                    Gift(crate::state::card::GiftKind::Food),
                    Offspring,
                    Buyback,
                    Squad,
                    AnyNumber,
                    Casualty,
                    CollectEvidence,
                ]
                .into_iter()
                .enumerate()
                {
                    costs.record(AnnouncedCost::Printed {
                        slot,
                        kind,
                        count: 2,
                    });
                }
                costs
            },
            additional_cost: Some(0),
            priced_modes: 1,
            hybrid: Some(hybrid),
            spending: Some(ManaSpending::AnyType),
            resolving: true,
            origin: None,
            window_keyword: Some(crate::state::permission::PlayKeyword::Suspend),
        },
    );
    register_rules(
        out,
        &CounterProvenance {
            cause: EventCause::Effect,
            replaced: true,
            training: true,
        },
    );
    register_rules(
        out,
        &ZoneSelection {
            owner: player,
            zone: ZoneType::Library,
            predicate: creature(),
        },
    );
    register_rules(
        out,
        &ManaSpent {
            amounts: [1, 0, 0, 0, 0, 0],
            entry_counters: 1,
            gains: vec![Keyword::Haste],
            copies: 1,
            cant_be_countered: true,
        },
    );
    register_rules(
        out,
        &PlayGrantExtension {
            any_color: true,
            prepared: true,
            face_down: true,
            condition: Some(&condition_text("permanent", &Condition::YourTurn)),
            play_lands: true,
            pay_life: true,
            put_lore_counter_on_source: true,
            until_your_next_end_step: true,
            one_of: true,
            group_plays: Some(2),
            cost_increase: Some(&ManaCost::parse("{1}")),
            lands_enter_tapped: true,
            warped: true,
            plotted: true,
            harmonize: true,
            adventure_only: true,
            until_next_turn_of: Some(true),
        },
    );
    register_rules(
        out,
        &EffectiveTrigger {
            inherited_from: None,
            origin: AbilityOrigin::Own,
            acquired: None,
            slot: 0,
            ability: *triggered(),
            program: true,
        },
    );
    register_rules(
        out,
        &Mana {
            mana: [0, 1, 0, 0, 0, 0],
            classes: Some(Box::new(vec![(mana_class, [1, 0, 0, 0, 0, 0])])),
        },
    );
    register_rules(
        out,
        &CopyEffect {
            of: CardDefId::ANONYMOUS,
            exceptions: vec![CopyException::Nonlegendary],
            linked_sets: Vec::new(),
        },
    );
    // Frame completion projects only these operation events.
    register_rules(out, &GameEvent::Scried { player, bottom: 0 });
    register_rules(out, &GameEvent::Proliferated { player });
    register_rules(out, &GameEvent::FacedDilemma { player });
    register_rules(out, &GameEvent::Surveilled { player });
    register_rules(
        out,
        &GameEvent::ManifestedDread {
            player,
            graveyard_cards: Vec::new(),
        },
    );
    register_rules(out, &GameEvent::Connived { player });
    // Explore operands are visible references, not serialized object IDs.
    out.push(runtime_token(TokenKind::Variant, "GameEvent::Explored"));
    register_rules(
        out,
        &GameEvent::RingTempted {
            player,
            bearer: None,
        },
    );
    register_rules(out, &GameEvent::Discovered { player, value: 0 });
    register_rules(out, &GameEvent::Investigated { player });
    register_rules(out, &GameEvent::Foraged { player });
    register_rules(out, &GameEvent::CollectedEvidence { player });
    register_rules(
        out,
        &GameEvent::SolvedCase {
            player,
            permanent: crate::state::game_object::PermanentId(0),
        },
    );
    register_rules(out, &GameEvent::GaveGift { player });
    register_rules(out, &GameEvent::LibrarySearched { player });
    register_rules(out, &Condition::Always);
    register_rules(out, &Condition::DuringMainPhase);
    register_rules(out, &Condition::DuringEndStep);
    register_rules(out, &Condition::DuringUntapStep);
    register_rules(out, &ObjectSelector::NextSpellYouCast);
    register_rules(out, &ObjectSelector::NextSpellOfType(CardType::Creature));
    register_rules(
        out,
        &ObjectSelector::GraveyardTopMatching {
            owner: crate::state::ability::PlayerSelector::You,
            predicate: Box::new(creature()),
        },
    );
    register_rules(out, &ObjectSelector::CounteredAbilitySources);
    register_rules(out, &Condition::SourceSuspended);
    register_rules(out, &ObjectSelector::TriggeringSpellTargets);
    register_rules(out, &ObjectSelector::TriggeringDamageRecipient);
    register_rules(out, &ObjectSelector::AttackedDefender);
    register_rules(
        out,
        &ObjectSelector::Stack {
            controller: Actor::Opponent,
        },
    );
    register_rules(out, &EffectValue::CounteredThisWay);
    register_rules(
        out,
        &EffectValue::TimesAdditionalCostPaid(AdditionalCostKind::AnyNumber),
    );
    register_rules(out, &crate::state::ability::SpellTargetFilter::Single);
    register_rules(out, &TriggerCondition::YouCycleThis);
    register_rules(out, &TriggerCondition::BecomesPlotted);
    register_rules(
        out,
        &TriggerCondition::BecomesAttached {
            subject: TriggerSubject::This,
            host_whose: Whose::controlled_by(Actor::Opponent),
            host: CardPredicate::nonland(),
            host_mana_value_at_most_attachment: true,
        },
    );
    register_rules(
        out,
        &TriggerCondition::TurnedFaceUp {
            subject: TriggerSubject::This,
            by: Actor::AnyPlayer,
        },
    );
    register_rules(
        out,
        &TriggerCondition::UnlocksDoor {
            door: crate::state::permanent::RoomDoor::Left,
        },
    );
    register_rules(out, &TriggerCondition::FullyUnlocksRoom { who: Actor::You });
    register_rules(
        out,
        &TriggerCondition::TappedForMana {
            subject: TriggerSubject::This,
        },
    );
    register_rules(
        out,
        &TriggerCondition::BecomesBlocked {
            subject: TriggerSubject::This,
            by: Some(creature()),
        },
    );
    register_rules(out, &TriggerCondition::BecomesClassLevel(2));
    register_rules(out, &TriggerCondition::ScryToBottom { who: Actor::You });
    register_rules(
        out,
        &TriggerCondition::LastCounterRemoved {
            subject: TriggerSubject::This,
            kind: counter,
        },
    );

    // The cards crate covers Effect with its exhaustive observability witnesses.
    for field in [
        "card_types",
        "definition",
        "index",
        "iterating",
        "name",
        "split_fused",
    ] {
        out.push(runtime_token(TokenKind::Field, field));
    }
    for variant in [
        "BindColor",
        "RestoreController",
        "SelectTargetRequirement",
        "HaveAbilitiesOf",
        "ExileNamed",
        "GrantPlay",
        "BecomePlotted",
    ] {
        out.push(runtime_token(
            TokenKind::Variant,
            &format!("Effect::{variant}"),
        ));
        out.push(runtime_token(
            TokenKind::Structure,
            &format!("/Effect::{variant}"),
        ));
    }

    register_retained_tokens(out);
}

/// Preserve published keys that no longer follow from the live serializer.
fn register_retained_tokens(out: &mut Vec<RuntimeToken>) {
    let mut add = |kind, name: &str| out.push(runtime_token(kind, name));
    add(TokenKind::Variant, "EventBinding::SacrificedBy");
    add(TokenKind::Field, "mode");
    add(TokenKind::Field, "tiered_mode");
    add(TokenKind::Text, "entry type");
    // Older catalogs included closing keys even for unit variants.
    for (owner, variants) in [
        ("SpellProfile", &["Omen", "BackFace", "Cleaved"][..]),
        ("LibraryEnd", &["Top", "Bottom", "BottomRandom"][..]),
        ("ZoneType", &["Stack", "Command"][..]),
        ("DamageTransform", &["PreventAll"][..]),
        ("ReplacementEffect", &["AdventureExile", "ReboundExile"][..]),
        (
            "EventCause",
            &["Effect", "Cost", "TurnAction", "StateBasedAction"][..],
        ),
        (
            "EventBinding",
            &[
                "None",
                "ThisWay",
                "Surveil",
                "Destroyed",
                "OwnSacrifices",
                "LifeLost",
                "Deaths",
                "Combat",
                "SacrificedBy",
                "Milled",
                "Amass",
            ][..],
        ),
        ("Bending", &["Water", "Earth", "Fire", "Air"][..]),
        (
            "How",
            &[
                "Tapped",
                "Sacrificed",
                "Exiled",
                "Discarded",
                "Returned",
                "Beheld",
                "Blighted",
                "Exerted",
            ][..],
        ),
        (
            "Toward",
            &[
                "Printed",
                "Waterbend",
                "Crew",
                "Alternative",
                "Convoke",
                "Improvise",
                "Delve",
                "Bargain",
                "Forage",
                "Saddle",
                "Station",
                "GraveyardExile",
                "Teamwork",
                "TapCreatureForMana",
            ][..],
        ),
        ("ManaExpiry", &["Step", "EndOfCombat", "EndOfTurn"][..]),
        (
            "LeaveStack",
            &[
                "Exile",
                "ExileInsteadOfGraveyard",
                "BottomOfLibraryInsteadOfGraveyard",
            ][..],
        ),
    ] {
        for variant in variants {
            add(TokenKind::Structure, &format!("/{owner}::{variant}"));
        }
    }
}

fn register_rules<T: serde::Serialize>(out: &mut Vec<RuntimeToken>, value: &T) {
    out.extend(
        crate::cards::tokens::rules_token_names(value, default_content_pack())
            .unwrap_or_else(|error| panic!("{}: {error}", std::any::type_name::<T>()))
            .into_iter()
            .map(|(kind, name)| runtime_token(kind, &name)),
    );
}

/// Rules at any depth can set a name, condition a play grant or restrict
/// attackers in an additional combat phase.
fn register_definition_rules(definition: &serde_json::Value, out: &mut Vocabulary) {
    use serde_json::Value;

    let mut stack = vec![definition];
    while let Some(value) = stack.pop() {
        match value {
            Value::Object(map) => {
                if let Some(name) = map
                    .get("named")
                    .or_else(|| map.get("SetName"))
                    .and_then(Value::as_str)
                {
                    out.content_name(name);
                }
                if let Some(condition) = map
                    .get("GrantPlay")
                    .or_else(|| map.get("ExileLinked"))
                    .and_then(|grant| grant.get("terms"))
                    .and_then(|terms| terms.get("condition"))
                {
                    let condition =
                        serde_json::from_value(condition.clone()).expect("serialized condition");
                    out.runtime.push(runtime_token(
                        TokenKind::Text,
                        &condition_text("permanent", &condition),
                    ));
                }
                if let Some(attackers) = map
                    .get("AdditionalCombatPhase")
                    .and_then(|phase| phase.get("attackers"))
                {
                    let predicate = serde_json::from_value(attackers.clone())
                        .expect("serialized attacker predicate");
                    out.record(
                        RecordNamespace::Restriction,
                        &predicate_description(&predicate, "creatures"),
                        None,
                    );
                }
                stack.extend(map.values());
            }
            Value::Array(items) => stack.extend(items),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colored_spells_has_a_policy_program_token() {
        let key = (
            TokenKind::Variant as u16,
            name_value("SourceQuality::ColoredSpells"),
        );
        assert!(record_names().iter().any(|fact| fact.token == Some(key)));
        assert!(PROGRAM_VOCABULARY.contains(&key));
    }

    #[test]
    fn shroud_fact_shares_the_keyword_token() {
        let key = (TokenKind::Variant as u16, name_value("Keyword::shroud"));
        let fact = RecordName {
            namespace: RecordNamespace::Token,
            name: "shroud".into(),
            value: name_value("shroud"),
            token: Some(key),
        };
        assert!(record_names().contains(&fact));
        assert!(PROGRAM_VOCABULARY.contains(&key));
    }

    #[test]
    fn play_grant_conditions_are_found_at_any_depth() {
        use crate::state::{
            ability::{Condition, Effect, ObjectSelector},
            permission::{PlayDuration, PlayTerms},
            predicate::CardPredicate,
        };
        let wizard = Condition::at_least(
            ObjectSelector::each_you_control(CardPredicate::default()).count(),
            1,
        );
        let nested = Effect::If {
            condition: Box::new(Condition::YourTurn),
            then: vec![Effect::GrantPlay {
                what: crate::state::ability::ObjectSelector::Moved,
                until: PlayDuration::WhileInZone,
                terms: Box::new(PlayTerms {
                    play_lands: true,
                    condition: Some(wizard.clone()),
                    ..PlayTerms::default()
                }),
                to_owner: false,
                keyword: None,
            }],
            otherwise: Effect::exile_top_to_play(1, PlayDuration::ThisTurn),
        };
        let json = serde_json::json!({ "abilities": [{ "effects": [nested] }] });
        let mut out = Vocabulary::default();
        register_definition_rules(&json, &mut out);
        assert_eq!(
            out.runtime,
            [runtime_token(
                TokenKind::Text,
                &condition_text("permanent", &wizard)
            )]
        );
    }

    #[test]
    fn seeded_tla_game_encodes_hybrid_payments() {
        use crate::{
            agent::{action::Action, observation::Observation},
            state::player::{GameSetup, ManaFloats, PlayerConfig},
            Game,
        };

        let deck = [
            ("Island".to_owned(), 12),
            ("Mountain".to_owned(), 12),
            ("Abandon Attachments".to_owned(), 8),
        ]
        .into_iter()
        .collect::<std::collections::BTreeMap<_, _>>();
        let mut setup = GameSetup::from(vec![
            PlayerConfig::new("first", deck.clone()),
            PlayerConfig::new("second", deck),
        ]);
        setup.mana_floats = [ManaFloats::All; 2];
        let mut game = Game::new(setup, 609, true);
        let mut saw_hybrid_payment = false;
        for _ in 0..2_000 {
            if game.is_game_over() {
                break;
            }
            let obs = Observation::new(&game, []);
            crate::policy_input::project(&game)
                .unwrap()
                .admit()
                .unwrap();
            saw_hybrid_payment |= obs
                .continuation
                .iter()
                .any(|frame| frame.mana_remaining.is_some() && !frame.hybrid.is_empty());
            let actions = &game.action_space().unwrap().actions;
            let slot = if let Some(land) = actions
                .iter()
                .position(|action| matches!(action, Action::PlayLand { .. }))
            {
                land
            } else if let Some(cast) = actions
                .iter()
                .position(|action| matches!(action, Action::CastSpell { .. }))
            {
                // Float surplus mana so there is a choice at payment time.
                if game.pooled_mana(game.agent_player()).total() < 6 {
                    actions
                        .iter()
                        .position(|action| matches!(action, Action::TapForMana { .. }))
                        .unwrap_or(cast)
                } else {
                    cast
                }
            } else {
                actions
                    .iter()
                    .position(|action| matches!(action, Action::PayCost { .. }))
                    .unwrap_or(0)
            };
            game.step(slot).unwrap();
        }
        assert!(game.is_game_over(), "the seeded game must finish");
        assert!(
            saw_hybrid_payment,
            "the game must reach a hybrid payment frame"
        );
    }

    #[test]
    fn record_names_are_unambiguous_within_a_namespace() {
        let names = record_names();
        let memory_names = crate::agent::decision_memory::decision_memory_names();
        let mut values = std::collections::BTreeMap::new();
        for name in &names {
            if let Some(previous) = values.insert((name.namespace, name.value), &name.name) {
                panic!("{previous:?} and {:?} share a hash", name.name);
            }
        }
        for (name, value) in &memory_names {
            if let Some(previous) = values.insert((RecordNamespace::Token, *value), name) {
                panic!("{previous:?} and {name:?} share a hash");
            }
        }
        assert!(names
            .iter()
            .any(|name| name.namespace == RecordNamespace::Restriction));
        assert!(names
            .iter()
            .any(|name| name.namespace == RecordNamespace::Name && name.name == "Humble Merchant"));
    }
}
