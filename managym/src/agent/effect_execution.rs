//! Viewer-safe effect execution, derived from the native frame and event owners.
//!
//! One exhaustive walk over the suspended caller chain writes the policy
//! occurrence: learning tokens carrying rules payloads and scalar progress, with
//! object identities replaced by slots in an explicit visible-reference table
//! that relation rows join to the same objects legal actions use. The same
//! walk renders the complete text and plain-language summaries, but only when
//! a decision context or capture asks for them: every policy observation runs
//! it without strings. Neither raw game serialization nor storage IDs enter
//! the policy or text view.

use crate::state::permission::PlayCost;
use crate::state::stack_object::AdditionalCostKind;
use crate::state::stack_object::TargetAnswers;
use serde::Serialize;

use crate::{
    agent::{
        ability_description::{
            counter_description, effects_description, mana_description, token_copies_description,
        },
        action::AgentError,
        continuation::{kind, ContinuationFrame, VisibleReference},
    },
    cards::{
        content_pack::{default_content_pack, spell_face},
        tokens::TokenWriter,
    },
    flow::{
        decision::{
            pile_members, Decision, DecisionBranch, FrameRef, PileOutcome, ResolutionRef,
            RetainedDeparture, ReturnAction, RootCompletion, SpendCompletion,
        },
        event::GameEvent,
        game::{ActivationSource, CastChoices, DivisionParent, Game, HarmonizeTap, PendingChoice},
        payment::{CostComponent, CostStage, Operation, Payment},
        proposed_event::{
            EntryFace, EventBatch, EventBinding, ProposedDamageTarget, ProposedEvent, TokenSource,
            ZoneEntry,
        },
        view::View,
    },
    state::{
        ability::{ContextMask, Effect, EffectValue},
        card::CardDefId,
        effect::CopyException,
        game_object::{AttachmentTarget, CopiableValues, ObjectId, PermanentLki, PlayerId, Target},
        mana::Mana,
        payment::{Contribution, How, PaymentReceipt, SpentMana, Toward},
        stack_object::{
            AnnouncedCost, AnnouncedCosts, CopiableSpell, Departed, SpellLki, StackObject,
        },
    },
};

mod execution_note;
use execution_note::{
    counted_counters, keyword_and_counter_facts, lki_characteristics_description, ExecutionNote,
};

/// Printed indices in the selected spell program. A single mode already has
/// a catalog join in the frame header.
#[cfg(test)]
pub(crate) fn chosen_spell_modes(frame: &ContinuationFrame) -> impl Iterator<Item = usize> + '_ {
    use crate::cards::tokens::{name_value, TokenKind};
    let label = (TokenKind::Text as u16, field::CHOSEN_MODES.value);
    let tokens = &frame.effect_execution;
    let list = (TokenKind::Structure as u16, name_value("["));
    tokens
        .windows(2)
        .position(|prefix| prefix == [label, list])
        .into_iter()
        .flat_map(|start| &tokens[start + 2..])
        .take_while(|(kind, _)| *kind == TokenKind::Integer as u16)
        .filter_map(|&(_, value)| usize::try_from(value).ok())
}

#[derive(Clone, Copy)]
struct ExecutionField {
    name: &'static str,
    value: i32,
}

impl std::fmt::Display for ExecutionField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

// Keep the catalog and projection on the same spelling. The test below checks
// every precomputed value against the wire format, including rare return points.
macro_rules! execution_fields {
    ($($id:ident, $name:literal, $value:literal;)*
     @uncatalogued $($other:ident, $text:literal, $hash:literal;)*) => {
        pub(crate) const EXECUTION_TEXT: &[&str] = &[$(field::$id.name),*];
        mod field {
            use super::ExecutionField;
            $(pub(super) const $id: ExecutionField = ExecutionField { name: $name, value: $value };)*
            $(pub(super) const $other: ExecutionField = ExecutionField { name: $text, value: $hash };)*
        }

        #[test]
        fn execution_field_values_match_the_catalog() {
            for field in [$(field::$id,)* $(field::$other),*] {
                assert_eq!(field.value, crate::cards::tokens::name_value(field.name), "{field}");
            }
        }
    };
}

execution_fields! {
    X, "X", 1_416_018_423;
    CONNIVE_COUNT, "connive count", 1_145_485_783;
    CONNIVE, "connive", 811_026_396;
    EXPLORE, "explore", 854_752_432;
    EXPLORING_CREATURE, "exploring creature", 466_709_480;
    POWER_AS_IT_LEFT_THE_GRAVEYARD, "power as it left the graveyard", 1_515_549_180;
    TOUGHNESS_AS_IT_LEFT_THE_GRAVEYARD, "toughness as it left the graveyard", 2_061_292_433;
    CONNIVING_CREATURE, "conniving creature", 1_509_130_976;
    ABILITY, "ability", 687_399_194;
    ACTIVATION_SOURCE, "activation source", 627_959_056;
    ACCEPTED_INSTRUCTIONS, "accepted instructions", 1_131_403_936;
    AMASSED, "amassed", 1_421_372_949;
    CAN_PROLIFERATE, "can proliferate", 1_236_595_475;
    CARDS_DRAWN_THIS_WAY, "cards drawn this way", 1_171_226_580;
    CARDS_REVEALED_THIS_WAY, "cards revealed this way", 190_206_764;
    PAYMENTS_MADE_THIS_WAY, "payments made this way", 400_286_482;
    CHOSEN_RESOLUTION_VALUE, "chosen resolution value", 1_651_915_742;
    CHOSEN_TO_PROLIFERATE, "chosen to proliferate", 1_864_079_695;
    COUNTERS_REMOVED_THIS_WAY, "counters removed this way", 739_612_772;
    COUNTERED_THIS_WAY, "countered this way", 1_251_270_980;
    DESTRUCTION_CAUSE, "destruction cause", 336_786_948;
    ENTERING_AURA, "entering Aura", 997_343_113;
    LEGAL_ATTACHMENT, "legal attachment", 1_180_798_175;
    LIFE_BID_PASSES, "life bid passes", 1_693_471_976;
    LIFE_BID_TOTALS, "life bid totals", 257_214_430;
    PENDING_DESTRUCTION, "pending destruction", 791_348_722;
    PLAYER_COUNTER_PLACEMENT, "player counter placement", 1_200_986_306;
    PLAYERS_ACCEPTING, "players accepting", 1_056_021_894;
    REVEALED_CARDS, "revealed cards", 60_802_283;
    CHOSEN_REVEALED_CARDS, "chosen revealed cards", 1_080_414_221;
    REVEALED_CHOICES_REMAINING, "revealed choices remaining", 1_426_029_656;
    CARD_TYPE_TO_CHOOSE, "card type to choose", 793_427_075;
    SUBTYPE_TO_CHOOSE, "subtype to choose", 1_445_107_762;
    CHOSEN_SO_FAR, "chosen so far", 1_868_745_638;
    CHOSEN_BY_EARLIER_PLAYERS, "chosen by earlier players", 1_399_316_420;
    VOTER, "voter", 2_090_189_070;
    VOTED_FOR, "voted for", 104_966_241;
    PLAYERS_STILL_TO_CHOOSE, "players still to choose", 2_121_124_200;
    AFTER_SELECTION, "after selection", 58_680_377;
    APPLIED_REPLACEMENTS, "applied replacements", 286_797_758;
    ATTACH_TO, "attach to", 1_205_783_538;
    BATCH, "batch", 672_086_082;
    BIND_MOVED, "bind moved", 1_610_940_006;
    BIND_MOVED_ATTACKING, "bind moved attacking", 1_024_383_196;
    BIND_MOVED_ATTACKING_PLAYER, "bind moved attacking player", 2_057_102_767;
    BIND_RESULT, "bind result", 68_528_113;
    CALLER_FRAME, "caller frame", 512_991_507;
    CAPTURED_ACTIVATION, "captured activation", 259_203_746;
    CASCADE_EXILED, "cascade exiled", 999_481_238;
    SPELL_MANA_VALUE_LIMIT, "spell mana value limit", 1_258_357_728;
    CAST_CHOICES, "cast choices", 1_985_290_549;
    CYCLING, "cycling", 2_120_832_838;
    QUOTA_TYPE, "quota type", 990_727_569;
    CAST_FROM_EXILE, "cast from exile", 60_313_789;
    CAST_FROM_HAND, "cast from hand", 385_969_815;
    CAST_FROM_GRAVEYARD, "cast from graveyard", 874_320_271;
    EXILE_INSTANTS_AND_SORCERIES, "exile instants and sorceries", 2_124_639_223;
    BOTTOM_OF_LIBRARY_INSTEAD_OF_GRAVEYARD, "bottom of library instead of graveyard", 294_263_828;
    CAST_FROM_LIBRARY, "cast from library", 1_085_385_024;
    CAST_PREDICATE, "cast predicate", 1_373_304_680;
    CAST_OWNER, "cast owner", 303_808_930;
    CARDS_TO_EXILE_REMAINING, "cards to exile remaining", 1_489_930_007;
    CHOICE, "choice", 1_676_827_681;
    COPY_ENTRY_COUNTERS, "copy entry counters", 1_069_870_485;
    CHOSEN_INSTRUCTION, "chosen instruction", 1_676_167_807;
    CHOSEN_OBJECT, "chosen object", 973_018_515;
    COMMIT_COMPLETION_EVENT, "commit completion event", 1_958_049_211;
    CONTRIBUTION, "contribution", 1_480_204_602;
    CONTROLLER, "controller", 1_490_102_004;
    COPY_DEFINITION, "copy definition", 1_332_332_666;
    COPY_OVERRIDES_FACES, "copy overrides faces", 2_010_541_554;
    COPY_EXCEPTIONS, "copy exceptions", 977_038_998;
    SPELL_BEING_COPIED, "spell being copied", 1_356_547_751;
    STACK_OBJECT_BEING_COPIED, "stack object being copied", 1_461_004_115;
    ORDERED_COPY_RECIPIENTS, "ordered copy recipients", 1_009_522_817;
    REMAINING_COPY_RECIPIENTS, "remaining copy recipients", 942_916_965;
    COPY_FRONT_FACE, "copy front face", 284_157_325;
    COUNTER_ON_DECLINE, "counter on decline", 358_373_152;
    COUNTER_PLACEMENT, "counter placement", 1_693_174_707;
    COUNTER_RECIPIENT, "counter recipient", 1_530_699_146;
    COUNTERS_REMAINING, "counters remaining", 1_654_644_067;
    CREATURES_CHOSEN_TO_TAP, "creatures chosen to tap", 1_792_742_496;
    PERMANENT_CHOSEN_FOR_COUNTER_REMOVAL, "permanent chosen for counter removal", 1_618_368_386;
    CREATE_TOKENS, "create tokens", 778_320_601;
    CREATED, "created", 136_528_616;
    CURRENT_CHARACTERISTICS, "current characteristics", 1_843_583_266;
    DAMAGE, "damage", 1_841_585_586;
    DAMAGE_SOURCE, "damage source", 1_657_327_564;
    DAMAGE_TARGET, "damage target", 1_963_797_481;
    DAMAGED, "damaged", 822_073_886;
    DAMAGED_PLAYER, "damaged player", 1_604_928_483;
    DISCARD_FROM_HAND, "discard from hand", 546_424_192;
    DRAW, "draw", 1_510_210_239;
    MILL, "mill", 2_145_892_915;
    BEGIN_TURN, "begin turn", 39_815_173;
    BEGIN_EXTRA_TURN, "begin extra turn", 1_002_546_514;
    DISCARDS_REMAINING, "discards remaining", 230_249_988;
    EFFECT_EXECUTION, "effect execution", 1_051_013_090;
    END_BATCH, "end batch", 1_158_243_276;
    END_THE_TURN, "end the turn", 1_469_538_377;
    ATTACKED_DEFENDER, "attacked defender", 77_088_198;
    ENTERING_CARD, "entering card", 704_694_794;
    ENTERING_DEFINITION, "entering definition", 1_347_440_180;
    ENTERS_ATTACHED_TO, "enters attached to", 1_018_646_517;
    ENTERS_BLOCKING, "enters blocking", 1_470_779_636;
    ENTERS_BACK_FACE_UP, "enters back face up", 1_865_255_980;
    ENTERS_FACE_DOWN, "enters face down", 2_123_497_937;
    ENTERS_TAPPED, "enters tapped", 1_056_554_125;
    ENTERS_TRANSFORMED, "enters transformed", 1_613_979_499;
    ENTRY_X, "entry X", 1_911_424_623;
    ENTRY_CONTROLLER, "entry controller", 1_697_464_720;
    ENTRY_CAST_FROM, "entry cast from", 125_583_671;
    CREATURE_TYPE_CHOICE, "creature type choice", 1_698_501_689;
    CHOSEN_CREATURE_TYPE, "chosen creature type", 1_918_039_437;
    ENTRY_COUNTERS, "entry counters", 1_097_446_062;
    RIOT_CHOICES_REMAINING, "riot choices remaining", 1_267_328_888;
    ENTRY_MODIFICATIONS, "entry modifications", 872_976_224;
    ENTRY_CONDITIONAL_COUNTERS, "entry conditional counters", 1_732_235_697;
    ENTRY_CHOICE, "entry choice", 1_109_138_806;
    CHOSEN_ON_ENTRY, "chosen on entry", 120_372_457;
    EVENT, "event", 2_081_010_413;
    EVENT_ORDINAL, "event ordinal", 67_256_667;
    EXCESS_DAMAGE, "excess damage", 175_437_631;
    DAMAGE_DEALT_THIS_WAY, "damage dealt this way", 1_900_580_753;
    DAMAGEEVENT_AMOUNT, "DamageEvent::Amount", 1_537_435_414;
    EXCLUDED, "excluded", 2_096_275_163;
    EXECUTION_HOLDER, "execution holder", 2_101_849_078;
    EXILED_WITH, "exiled with", 2_025_131_488;
    FINISH_ABILITY, "finish ability", 675_027_272;
    FINISH_SPELL, "finish spell", 2_114_043_914;
    FINISH_STATE_BASED_ACTIONS, "finish state-based actions", 1_283_992_189;
    GRANT_INDEX, "grant index", 2_134_150_561;
    GRANTOR, "grantor", 659_121_847;
    HARMONIZE_TAP, "harmonize tap", 1_798_441_349;
    FACE_UP_PILE, "face-up pile", 1_217_692_922;
    FIRST_PILE, "first pile", 1_378_798_877;
    SECOND_PILE, "second pile", 2_040_031_840;
    REVEALED_LIBRARY_CARDS, "revealed library cards", 364_958_569;
    UNASSIGNED_PERMANENTS, "unassigned permanents", 1_336_705_049;
    FACE_DOWN_PILE_SIZE, "face-down pile size", 894_763_339;
    IF_DECLINED, "if declined", 1_836_063_412;
    DISCARD_COST, "discard cost", 849_022_575;
    IF_NONE_SELECTED, "if none selected", 500_517_468;
    IF_PAID, "if paid", 1_104_236_141;
    INHERITED_DEFINITION, "inherited definition", 120_505_360;
    INSPECTED, "inspected", 1_810_257_133;
    INSTRUCTIONS, "instructions", 1_814_839_660;
    ITERATION_INSTRUCTIONS, "iteration instructions", 1_591_582_524;
    KEPT_ON_TOP, "kept on top", 1_358_880_866;
    LAST_KNOWN_ATTACKING, "last known attacking", 291_356_214;
    LAST_KNOWN_CHARACTERISTICS, "last known characteristics", 275_208_217;
    LAST_KNOWN_CREATURE, "last known creature", 485_536_019;
    LAST_KNOWN_IN_COMBAT, "last known in combat", 362_194_292;
    LAST_KNOWN_LAND, "last known land", 1_296_186_920;
    LAST_KNOWN_TAPPED, "last known tapped", 1_123_505_023;
    LAST_KNOWN_SADDLED, "last known saddled", 1_685_521_732;
    LAST_KNOWN_ENTERED_THIS_TURN, "last known entered this turn", 1_538_641_806;
    LAST_KNOWN_ATTACHMENT, "last known attachment", 350_068_897;
    LAST_KNOWN_DEFINITION, "last known definition", 852_200_331;
    LAST_KNOWN_SPELL, "last known spell", 1_342_248_655;
    LAST_KNOWN_SPELL_PROFILE, "last known spell profile", 1_585_884_021;
    LAST_KNOWN_SPELL_X, "last known spell X", 1_585_135_825;
    LAST_KNOWN_KICKER, "last known kicker", 866_802_889;
    SACRIFICE_AT_NEXT_CLEANUP, "sacrifice at next cleanup", 2_055_918_412;
    LEGEND_GROUP, "legend group", 938_699_282;
    LEGENDS_KEPT, "legends kept", 2_049_538_763;
    LIBRARY_END, "library end", 399_465_666;
    LIBRARY_ORDER, "library order", 416_184_193;
    LIFE_CHANGE, "life change", 449_538_432;
    LIFE_LOST_THIS_WAY, "life lost this way", 128_606_339;
    LIFE_PAID, "life paid", 826_230_075;
    LINKED_EXILE, "linked exile", 829_105_856;
    LINKED_RETURN, "linked return", 980_134_413;
    LINKED_SOURCE, "linked source", 817_497_472;
    MELD_COMPONENT, "meld component", 1_161_088_071;
    MANA_SPENT, "mana spent", 200_555_410;
    SPENDING_OPTION, "spending option", 688_047_778;
    COST_SACRIFICE, "cost sacrifice", 548_174_427;
    MAXIMUM_TOTAL_MANA_VALUE, "maximum total mana value", 1_961_896_528;
    REMAINING_TOTAL_MANA_VALUE, "remaining total mana value", 261_058_109;
    ONE_CARD_PER_SLOT_SLOTS, "one card per slot, slots", 892_143_337;
    MAXIMUM_TOTAL_POWER, "maximum total power", 201_847_237;
    MAY_COPY, "may copy", 1_426_132_161;
    CHOSEN_MODES, "chosen modes", 1_573_880_061;
    MODE, "mode", 758_274_956;
    MOVED, "moved", 1_318_186_577;
    MOVING_OBJECT, "moving object", 1_339_559_140;
    NAMED_SEARCH, "named search", 1_482_568_625;
    EXILED_FROM_HAND, "exiled from hand", 1_606_657_088;
    INHERITED_TARGET, "inherited target", 1_626_979_872;
    NEW_TARGET, "new target", 936_106_148;
    NORMAL_COMBAT_DAMAGE, "normal combat damage", 1_348_895_604;
    ONCE_EACH_TURN_ABILITY, "once each turn ability", 567_946_088;
    ONCE_EACH_TURN_SOURCE, "once each turn source", 257_733_169;
    OPTIONAL, "optional", 214_280_224;
    ORDERED_PREFIX, "ordered prefix", 2_088_504_136;
    PAID_ACTIVATION, "paid activation", 367_232_875;
    PAID_ANNOUNCEMENT, "paid announcement", 320_502_079;
    RESUME_DISCARD_PAYMENT, "resume discard payment", 1_376_729_180;
    DISCARD_CAUSE, "discard cause", 461_056_160;
    DISCARD_CONTROLLER, "discard controller", 594_406_261;
    RESOLVING_CONTROLLER, "resolving controller", 2_087_038_947;
    DISCARD_SOURCE, "discard source", 2_090_931_957;
    SHUFFLE_LIBRARY_AFTER_MOVE, "shuffle library after move", 525_586_047;
    COUNTERED_BY, "countered by", 1_350_019_195;
    PAID_BY, "paid by", 672_119_637;
    PAID_SOURCE, "paid source", 1_904_956_607;
    TURN_FACE_UP, "turn face up", 57_314_913;
    UNLOCK_DOOR, "unlock door", 1_809_432_700;
    TAKE_COMPANION, "take companion", 2_125_495_068;
    PAID_SPELL, "paid spell", 1_038_706_772;
    PAY_CASTING_COSTS, "pay casting costs", 436_156_142;
    PAYER, "payer", 894_201_549;
    PLACED_ON_BOTTOM, "placed on bottom", 472_569_541;
    PLACEMENT, "placement", 2_110_913_539;
    PRE_EVENT_OBJECT, "pre-event object", 436_258_701;
    COMBAT_DAMAGE_SOURCE, "combat damage source", 1_877_961_499;
    ANOTHER_DAMAGE_STEP, "another damage step", 457_402_328;
    FIRST_STRIKE_PARTICIPANT, "first-strike participant", 2_102_834_135;
    MINIMUM_ASSIGNMENT, "minimum assignment", 30_696_166;
    LAST_BLOCKER, "last blocker", 497_586_067;
    ASSIGNED_COMBAT_DAMAGE, "assigned combat damage", 363_407_067;
    REMAINING, "remaining", 93_778_303;
    REMAINING_INSTRUCTIONS, "remaining instructions", 1_118_020_988;
    REMAINING_ITERATION_SUBJECTS, "remaining iteration subjects", 700_894_380;
    REMAINING_PAYMENT, "remaining payment", 513_060_930;
    REMAINING_TARGET, "remaining target", 699_643_464;
    REPLACEMENT, "replacement", 1_495_880_582;
    REPLACEMENT_OPTION, "replacement option", 823_916_392;
    REPLACEMENT_SOURCE, "replacement source", 1_830_729_329;
    RETARGET, "retarget", 1_270_396_411;
    RETARGETED_STACK_OBJECT, "retargeted stack object", 261_490_605;
    RETURN, "return", 1_413_446_917;
    RETURNS_REMAINING, "returns remaining", 1_450_512_911;
    SACRIFICED_OBJECT, "sacrificed object", 1_305_105_883;
    SACRIFICES_REMAINING, "sacrifices remaining", 1_821_725_106;
    SACRIFICING_PLAYER, "sacrificing player", 630_667_238;
    EXPLOITER, "exploiter", 138_129_775;
    SAVED_DECISION, "saved decision", 1_381_462_770;
    SELECTED, "selected", 981_281_525;
    SELECTED_FOR_DISCARD, "selected for discard", 1_898_573_872;
    SELECTED_FOR_GRAVEYARD, "selected for graveyard", 92_509_674;
    SELECTED_SO_FAR, "selected so far", 644_754_180;
    SELECTION, "selection", 1_653_876_681;
    SELECTION_DOMAIN, "selection domain", 2_024_829_995;
    SELECTION_LIMITS, "selection limits", 94_613_034;
    SNAPSHOT, "snapshot", 529_405_485;
    SOURCE_AFTER_COST, "source after cost", 1_248_424_556;
    SOURCE_TRANSFORMS, "source transforms", 980_167_927;
    SPELL, "spell", 276_576_197;
    TARGET, "target", 1_435_709_439;
    TARGET_CLAUSES, "target clauses", 1_787_582_750;
    TARGET_DIVISIONS, "target divisions", 536_753_211;
    TARGET_ELIGIBILITY, "target eligibility", 783_934_009;
    THIS_WAY, "this way", 1_919_055_770;
    TOKEN_DEFINITION, "token definition", 1_401_054_199;
    ADDED_TOKEN_DEFINITION, "added token definition", 635_172_815;
    ADDED_TOKENS, "added tokens", 632_852_821;
    TRIGGERING_PLAYER, "triggering player", 1_064_204_930;
    TURN_ACTION, "turn action", 160_466_498;
    ZONE_MOVE, "zone move", 1_496_800_004;
    RESUME_PAYMENT_AFTER_ITS_COSTS, "resume payment after its costs", 1_422_211_860;
    DELVE, "delve", 1_050_698_786;
    CHOOSE_THE_NEXT_CONNIVER, "choose the next conniver", 1_571_216_428;
    STILL_TO_CONNIVE, "still to connive", 1_417_995_020;
    CAST_WITH, "cast with", 156_978_266;
    CONSPIRE_GRANTOR, "conspire grantor", 1_083_936_172;
    CASUALTY_GRANTOR, "casualty grantor", 1_425_093_643;
    SURVEILLED_ON_TOP, "surveilled on top", 1_022_550_419;
    SCRIED_TO_BOTTOM, "scried to bottom", 2_086_271_182;

    // Keep these existing emissions outside the catalog and subject to the
    // same registration assertion until the vocabulary changes.
    @uncatalogued
    GIFT_RECIPIENT, "gift recipient", 6_776_687;
    EXHAUST, "exhaust", 1_889_181_533;
    EMERGE_SACRIFICE, "emerge sacrifice", 1_780_721_448;
    CANT_BE_REGENERATED, "can't be regenerated", 1_440_999_723;
    LINKED_CHAMPION, "linked champion", 399_775_843;
    COUNTERS_MOVED_THIS_WAY, "counters moved this way", 783_780_741;
}

/// The text products of a walk: every fact in `name: value` form for the LLM
/// view, and the plain-language pending summaries Academy shows.
#[derive(Default)]
struct Text {
    notes: Vec<String>,
    summary: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct EncodedCharacteristics {
    source: PermanentLki,
    tokens: Box<[(u16, i32)]>,
}

enum CharacteristicSource<'a> {
    Fresh,
    Move(&'a RetainedDeparture),
    Target,
}

impl EncodedCharacteristics {
    fn encode(source: &PermanentLki) -> Box<[(u16, i32)]> {
        crate::cards::tokens::rules_tokens(&characteristic_values(source), default_content_pack())
            .expect("last known characteristic tokens")
            .into_boxed_slice()
    }

    fn new(source: &PermanentLki) -> Self {
        Self {
            source: source.clone(),
            tokens: Self::encode(source),
        }
    }
}

fn characteristic_values(lki: &PermanentLki) -> impl Serialize + '_ {
    let PermanentLki {
        designations: _,
        copiable: _,
        transforms,
        inherited_from,
        granted_abilities,
        keywords,
        permanent: _,
        creature_types,
        battlefield,
        attached_to: _,
        attachments: _,
        meld_partner: _, // Physical components have their own viewer references on arrival.
        abilities_lost,
        dealt_damage_this_turn,
        saddled: _,
        power,
        toughness,
        counters,
        object: _,
        owner,
        controller,
        definition_id: _,
        presentation_id: _,
    } = lki;
    let counter_values: Vec<_> = counters.iter().collect();
    (
        (
            transforms,
            inherited_from,
            granted_abilities,
            keywords,
            creature_types,
        ),
        (
            // A tuple, not the struct: field names would be
            // unregistered execution tokens.
            (
                &battlefield.types,
                &battlefield.subtypes,
                &battlefield.supertypes,
                &battlefield.colors,
                &battlefield.name,
                battlefield.mana_value,
                battlefield.is_legendary,
                battlefield.token,
                battlefield.attacking,
                battlefield.in_combat,
                battlefield.tapped,
            ),
            abilities_lost,
            dealt_damage_this_turn,
            power,
            toughness,
            counter_values,
            // Every departed permanent left the battlefield; kept so this
            // frozen program projection's tokens do not move.
            crate::state::zone::ZoneType::Battlefield,
            owner,
            controller,
        ),
    )
}

struct Projection<'a, 'game> {
    visible: &'a View<'game>,
    tokens: TokenWriter<'static>,
    /// Whether any retained fact has been written. Nothing retained means no
    /// execution occurrence at all: no marker, holder or relation row.
    started: bool,
    references: Vec<VisibleReference>,
    text: Option<Text>,
    objects_read: Vec<ObjectId>,
}

impl<'a, 'game> Projection<'a, 'game> {
    fn new(visible: &'a View<'game>, text: bool) -> Self {
        Self {
            visible,
            tokens: TokenWriter::new(default_content_pack()),
            started: false,
            references: Vec::new(),
            text: text.then(Text::default),
            objects_read: Vec::new(),
        }
    }

    fn note(&mut self, line: impl FnOnce() -> String) {
        if let Some(text) = &mut self.text {
            text.notes.push(line());
        }
    }

    fn summary(&mut self, line: impl FnOnce() -> String) {
        if let Some(text) = &mut self.text {
            text.summary.push(line());
        }
    }

    /// One retained fact: its name token, then the rules value itself. Serde
    /// values delimit themselves, so no tuple wrapper is needed. The first
    /// fact opens the occurrence with a marker that separates it from the
    /// frame's captured program, which shares the fact id.
    fn field<T: Serialize + ExecutionNote>(&mut self, name: ExecutionField, value: &T) {
        self.field_with_note(name, value, || value.note());
    }

    /// [`Self::field`] for words the value cannot own: an anonymous tuple, or
    /// text naming a visible reference.
    fn field_with_note<T: Serialize>(
        &mut self,
        name: ExecutionField,
        value: &T,
        note: impl FnOnce() -> String,
    ) {
        self.field_tokens(name, value);
        self.note(|| format!("{name}: {}", note()));
    }

    fn field_tokens<T: Serialize>(&mut self, name: ExecutionField, value: &T) {
        self.field_name(name);
        self.tokens
            .append_rules(value)
            .expect("projected rules tokens");
    }

    fn text_field(&mut self, name: ExecutionField, text: ExecutionField) {
        self.field_name(name);
        self.tokens.append_static_text(text.value);
        self.note(|| format!("{name}: {text}"));
    }

    fn field_name(&mut self, field: ExecutionField) {
        let name = field.name;
        debug_assert!(
            EXECUTION_TEXT.contains(&name),
            "unregistered execution field: {name}"
        );
        if !self.started {
            self.tokens.reserve(16);
            self.started = true;
            self.field(field::EFFECT_EXECUTION, &true);
        }
        self.tokens.append_static_text(field.value);
    }

    fn reference_slot(&mut self, reference: VisibleReference) -> usize {
        self.references
            .iter()
            .position(|existing| *existing == reference)
            .map(|index| index + 1)
            .unwrap_or_else(|| {
                self.references.push(reference);
                self.references.len()
            })
    }

    fn reference(&mut self, name: ExecutionField, reference: VisibleReference) {
        let slot = self.reference_slot(reference);
        self.field(name, &slot);
        self.note(|| format!("{name}: E{slot}"));
    }

    fn label(reference: VisibleReference) -> String {
        if let Some(player) = reference.player {
            return format!("Seat {}", player + 1);
        }
        reference
            .definition
            .and_then(|id| {
                default_content_pack()
                    .definition(crate::state::card::CardDefId(id))
                    .map(|definition| definition.name.to_string())
            })
            .unwrap_or_else(|| "an unrevealed object".into())
    }

    fn object(&mut self, name: ExecutionField, object: ObjectId) {
        self.reference(name, self.visible.reference(object));
        self.retained_object(object);
    }

    fn once_each_turn(&mut self, key: Option<crate::state::ability::AbilityKey>) {
        if let Some(key) = key {
            self.object(field::ONCE_EACH_TURN_SOURCE, key.source);
            self.field(field::ONCE_EACH_TURN_ABILITY, &key.slot.index());
        }
    }

    fn retained_object(&mut self, object: ObjectId) {
        if let Some(lki) = self.visible.game.object_lki(object) {
            self.lki(lki, CharacteristicSource::Fresh);
        }
    }

    fn retained_target(&mut self, target: Target, departed: Option<&Departed>) {
        match target {
            Target::Permanent(id) => {
                if let Some(lki) = self.visible.game.departed_permanent_lki(id) {
                    self.lki(lki, CharacteristicSource::Target);
                }
            }
            // A live spell's stack row already carries these facts.
            Target::StackSpell(object) => {
                if let Some(spell) = self
                    .visible
                    .game
                    .state
                    .spell_lki
                    .get(&object)
                    .filter(|_| self.first_object_read(object))
                {
                    self.spell_lki(spell);
                    if let Some(copy) = departed
                        .and_then(Departed::spell)
                        .filter(|copy| copy.spell.object == object)
                    {
                        self.copiable_spell(copy);
                    }
                }
            }
            // A countered or resolved ability keeps its announced targets.
            Target::StackAbility(_) => {
                if let Some(Departed::Ability(ability)) = departed.filter(|copy| {
                    matches!(copy, Departed::Ability(ability) if ability.as_target() == target)
                }) {
                    self.division(ability.targets(), ability.target_divisions());
                    for target in ability.targets() {
                        self.target(field::TARGET, *target);
                    }
                }
            }
            _ => {}
        }
    }

    /// Each frame writes at most one occurrence for this object.
    fn first_object_read(&mut self, object: ObjectId) -> bool {
        if self.objects_read.contains(&object) {
            return false;
        }
        self.objects_read.push(object);
        true
    }

    /// A departed spell as it last existed on the stack (CR 608.2h): what a
    /// trigger reading "that spell" will see after it is countered.
    fn spell_lki(&mut self, spell: &SpellLki) {
        let definition = VisibleReference::definition(Some(spell.definition_id));
        self.reference(field::PRE_EVENT_OBJECT, definition);
        self.field(field::LAST_KNOWN_DEFINITION, &spell.definition_id);
        self.field_with_note(
            field::LAST_KNOWN_SPELL,
            &(spell.mana_value, &spell.colors, spell.spent.total()),
            || {
                format!(
                    "mana value {}, {} color(s), {} mana spent",
                    spell.mana_value,
                    spell.colors.len(),
                    spell.spent.total()
                )
            },
        );
        if spell.x != 0 {
            self.field(field::LAST_KNOWN_SPELL_X, &spell.x);
        }
        if !spell.profile.is_front() {
            self.field(field::LAST_KNOWN_SPELL_PROFILE, &spell.profile);
        }
        let game = self.visible.game;
        self.summary(|| {
            let name = if spell.profile.is_front() {
                Self::label(definition)
            } else {
                game.state
                    .recorded_spell_printing(spell.object, spell.profile)
                    .name
                    .to_string()
            };
            format!(
                "Last known spell {}: mana value {}, {} color(s), {} mana spent.",
                name,
                spell.mana_value,
                spell.colors.len(),
                spell.spent.total()
            )
        });
    }

    fn copiable_spell(&mut self, copy: &CopiableSpell) {
        let spell = &copy.spell;
        self.field(field::X, &spell.x);
        self.field(
            field::LAST_KNOWN_KICKER,
            &spell.announced_costs.has_optional_additional_cost(),
        );
        if spell.flash_cleanup_sacrifice {
            self.field(field::SACRIFICE_AT_NEXT_CLEANUP, &true);
        }
        if let Some(recipient) = spell.gift_recipient {
            self.field(field::GIFT_RECIPIENT, &recipient);
        }
        self.spell_modes(&spell.bound.chosen_modes());
        self.division(&spell.answers.chosen, &spell.answers.divisions);
        self.field(field::TARGET_CLAUSES, &spell.answers.indices().as_slice());
        for target in &spell.answers.chosen {
            self.target(field::TARGET, *target);
        }
    }

    /// An attachment names its object, or the enchanted player's seat.
    fn attachment(&mut self, name: ExecutionField, attachment: AttachmentTarget) {
        self.attachment_reference(name, attachment);
        if let Some(object) = attachment.object() {
            self.retained_object(object);
        }
    }

    /// An attachment's reference without retaining its object.
    fn attachment_reference(&mut self, name: ExecutionField, attachment: AttachmentTarget) {
        let reference = match attachment {
            AttachmentTarget::Permanent(object) | AttachmentTarget::Card(object) => {
                self.visible.reference(object)
            }
            AttachmentTarget::Player(seat) => VisibleReference::player(seat as usize),
        };
        self.reference(name, reference);
    }

    fn object_id(&mut self, name: ExecutionField, object_id: ObjectId) {
        self.reference(name, self.visible.object_reference(object_id));
    }

    fn target(&mut self, name: ExecutionField, target: Target) {
        self.reference(name, self.visible.target(target).reference);
    }

    fn connive_count(&mut self, count: i32) {
        if count != 1 {
            self.field(field::CONNIVE_COUNT, &count);
        }
    }

    fn objects(&mut self, name: ExecutionField, objects: &[ObjectId]) {
        if objects.is_empty() {
            return;
        }
        let visible = self.visible;
        self.summary(|| {
            format!(
                "{name}: {}.",
                objects
                    .iter()
                    .map(|object| Self::label(visible.reference(*object)))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        });
        self.field(name, &objects.len());
        for object in objects {
            self.object(name, *object);
        }
    }

    fn object_ids(&mut self, name: ExecutionField, object_ids: &[ObjectId]) {
        if object_ids.is_empty() {
            return;
        }
        let visible = self.visible;
        self.summary(|| {
            format!(
                "{name}: {}.",
                object_ids
                    .iter()
                    .map(|object_id| Self::label(visible.object_reference(*object_id)))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        });
        self.object_id_fields(name, object_ids);
    }

    fn object_id_fields(&mut self, name: ExecutionField, object_ids: &[ObjectId]) {
        if object_ids.is_empty() {
            return;
        }
        self.field(name, &object_ids.len());
        for object_id in object_ids {
            self.object_id(name, *object_id);
        }
    }

    fn effects(&mut self, name: ExecutionField, effects: &[Effect]) {
        if !effects.is_empty() {
            if let Some(text) = &mut self.text {
                let description = format!("{name}: {}", effects_description(effects));
                text.summary.push(description.clone());
                text.notes.push(description);
            }
            self.field(name, &effects);
        }
    }

    fn decision_instructions(&mut self, decision: &Decision) {
        for (branch, effects) in decision.instructions() {
            let label = match branch {
                DecisionBranch::Chosen => field::CHOSEN_INSTRUCTION,
                DecisionBranch::Selected => field::AFTER_SELECTION,
                DecisionBranch::NoneSelected => field::IF_NONE_SELECTED,
                DecisionBranch::Paid => field::IF_PAID,
                DecisionBranch::Declined => field::IF_DECLINED,
                DecisionBranch::Accepted => field::ACCEPTED_INSTRUCTIONS,
                DecisionBranch::Mode(index) => {
                    self.field(field::MODE, &index);
                    field::INSTRUCTIONS
                }
            };
            self.effects(label, effects);
        }
    }

    fn finish(mut self, frame: &mut ContinuationFrame) {
        if !self.started {
            // A text-only line retains no fact for the policy.
            if let Some(text) = self.text.filter(|text| !text.summary.is_empty()) {
                frame.effect_execution_summary = text.summary;
            }
            return;
        }
        // Fact programs are routed to the controller's player row. Explicitly
        // join that holder even for focus-free choices with no source/targets,
        // so continuation-to-action context can read the retained program.
        self.reference(
            field::EXECUTION_HOLDER,
            VisibleReference::player(frame.controller),
        );
        let tokens = self.tokens.into_rules_tokens();
        debug_assert!(
            frame.effect_execution.is_empty() || frame.effect_execution == tokens,
            "the text pass must reproduce the policy occurrence"
        );
        frame.effect_execution = tokens;
        frame.effect_execution_references = self.references;
        if let Some(text) = self.text {
            frame.effect_execution_summary = text.summary;
            frame.effect_execution_description = Some(text.notes.join("; "));
        }
    }

    fn return_action(&mut self, frame: FrameRef<'_>) -> Result<(), AgentError> {
        match &frame.return_to {
            ReturnAction::Root => self.completion(frame.root)?,
            ReturnAction::StateBased => {
                self.summary(|| "Finish the pending state-based actions before priority.".into());
                self.text_field(field::RETURN, field::FINISH_STATE_BASED_ACTIONS);
                self.completion(frame.root)?;
            }
            ReturnAction::Connive {
                remaining, count, ..
            } => {
                self.connive_count(*count);
                self.objects(field::STILL_TO_CONNIVE, remaining);
            }
            ReturnAction::Return
            | ReturnAction::Manifested
            | ReturnAction::Selection { .. }
            | ReturnAction::Pass
            | ReturnAction::ResolutionPayment => {
                self.text_field(field::RETURN, field::CALLER_FRAME)
            }
            ReturnAction::Resume(_) => self.text_field(field::RETURN, field::SAVED_DECISION),
            ReturnAction::ManaOutput(output) => {
                self.summary(|| "Produce the mana after the remaining costs.".into());
                self.text_field(field::RETURN, field::PAID_ACTIVATION);
                self.field(field::PAYER, &output.player);
                if let Some(source) = output.source {
                    self.object_id(field::ACTIVATION_SOURCE, source);
                }
                if let Some(chosen) = &output.chosen {
                    self.field(field::ENTRY_CHOICE, chosen.as_ref());
                }
                self.effects(
                    field::CAPTURED_ACTIVATION,
                    std::slice::from_ref(&output.output),
                );
                self.effects(field::REMAINING_INSTRUCTIONS, &output.suffix);
            }
            ReturnAction::Event(event) => self.completion_event(event)?,
            ReturnAction::DiscardDuringResolution(_) => {
                self.text_field(field::RETURN, field::RESUME_DISCARD_PAYMENT)
            }
        }
        Ok(())
    }

    fn completion_event(&mut self, event: &GameEvent) -> Result<(), AgentError> {
        self.text_field(field::RETURN, field::COMMIT_COMPLETION_EVENT);
        let (operation, _, player) = completion_terms(event)?;
        if let GameEvent::Explored {
            explorer, revealed, ..
        } = event
        {
            // CR 701.44d uses the revealed appearance. Join it through the
            // viewer's references, never serialize the two object IDs.
            self.text_field(field::EVENT, field::EXPLORE);
            self.field(field::CONTROLLER, &player);
            self.object(field::EXPLORING_CREATURE, *explorer);
            let visible = self.visible;
            self.summary(|| {
                format!(
                    "Finish exploring with {} after this choice.",
                    Self::label(visible.reference(*explorer))
                )
            });
            self.object_ids(field::REVEALED_CARDS, revealed.as_slice());
        } else {
            self.summary(|| format!("Complete the {operation} after these choices."));
            self.field_with_note(field::EVENT, event, || {
                format!("{operation} by {}", player.note())
            });
        }
        Ok(())
    }

    fn completion(&mut self, completion: &RootCompletion) -> Result<(), AgentError> {
        // Caller frames themselves appear once in the borrowed root-first walk.
        // A standalone root frame returning to priority retains nothing.
        match completion {
            RootCompletion::Priority => {}
            RootCompletion::TurnFaceUp { object, x, .. } => {
                self.object_id(field::TURN_FACE_UP, *object);
                if *x > 0 {
                    self.field(field::X, x);
                }
            }
            RootCompletion::UnlockDoor { object, .. } => {
                self.object_id(field::UNLOCK_DOOR, *object)
            }
            RootCompletion::TakeCompanion(card) => self.object_id(
                field::TAKE_COMPANION,
                self.visible.game.state.object_of(*card),
            ),
            RootCompletion::Continue | RootCompletion::PlayLand { .. } => {
                self.text_field(field::RETURN, field::TURN_ACTION)
            }
            RootCompletion::EndTurn => {
                self.summary(|| {
                    "The turn is ending. Cleanup follows the state-based actions.".into()
                });
                self.text_field(field::RETURN, field::END_THE_TURN);
            }
            RootCompletion::Ability(id) => {
                self.text_field(field::RETURN, field::FINISH_ABILITY);
                self.target(field::ABILITY, Target::StackAbility(*id));
            }
            RootCompletion::Spell {
                object: object_id,
                attach_to,
            } => {
                self.text_field(field::RETURN, field::FINISH_SPELL);
                self.object_id(field::SPELL, *object_id);
                if let Some(attachment) = attach_to {
                    self.attachment(field::ATTACH_TO, *attachment);
                }
            }
            RootCompletion::CostStep { payment, delve } => {
                self.text_field(field::RETURN, field::RESUME_PAYMENT_AFTER_ITS_COSTS);
                if let Some(object) = delve {
                    self.object_id(field::DELVE, *object);
                }
                self.announced_receipt(payment)?;
                self.payment(payment)?;
            }
            RootCompletion::Paid { player, payment } => {
                self.paid_summary();
                // Unfinished: the source's own printed cost is paid last.
                if !payment.receipt.is_empty() {
                    self.announced_receipt(payment)?;
                }
                self.text_field(field::RETURN, field::PAID_ANNOUNCEMENT);
                self.field(field::PAYER, player);
                self.payment(payment)?;
            }
            RootCompletion::Activated {
                ability,
                source_after_cost,
                cycling,
                exhaust,
            } => {
                self.paid_summary();
                self.text_field(field::RETURN, field::PAID_ACTIVATION);
                if *cycling {
                    self.field(field::CYCLING, cycling);
                }
                if *exhaust {
                    self.field(field::EXHAUST, exhaust);
                }
                self.object(field::ACTIVATION_SOURCE, ability.source_object());
                self.field(field::CONTROLLER, &ability.controller);
                self.field(field::ABILITY, &ability.ability_index);
                self.field(field::X, &ability.x);
                self.field(field::SOURCE_TRANSFORMS, &ability.source_transforms);
                self.field(field::INHERITED_DEFINITION, &ability.inherited_from);
                self.effects(field::CAPTURED_ACTIVATION, &ability.bound.displayed());
                for target in &ability.answers.chosen {
                    self.target(field::TARGET, *target);
                }
                if let Some(grant) = ability.acquired.and_then(|grant| grant.attachment) {
                    self.object(field::GRANTOR, grant.grantor);
                    self.field(field::GRANT_INDEX, &grant.index);
                }
                if let Some(object_id) = source_after_cost {
                    self.object_id(field::SOURCE_AFTER_COST, *object_id);
                }
            }
        }
        Ok(())
    }

    fn spell_modes(&mut self, chosen: &[usize]) {
        if chosen.len() > 1 {
            self.field(field::CHOSEN_MODES, &chosen);
        } else {
            self.field(field::MODE, &chosen.first());
        }
    }

    fn activation_answers(&mut self, modes: &[usize], answers: &TargetAnswers) {
        if !modes.is_empty() {
            self.spell_modes(modes);
        }
        self.division(&answers.chosen, &answers.divisions);
    }

    fn division(&mut self, targets: &[Target], divisions: &[i32]) {
        if !divisions.iter().any(|&amount| amount > 0) {
            return;
        }
        self.field(field::TARGET_DIVISIONS, &divisions);
        let visible = self.visible;
        self.summary(|| division_description(visible, targets, divisions));
    }

    fn focus_label(visible: &View<'_>, object: ObjectId) -> String {
        let name = Self::label(visible.reference(object));
        match visible.focus_id(object) {
            Some(id) => format!("{name} #{}", id.0),
            None => name,
        }
    }

    fn cost_grantors(&mut self, costs: &AnnouncedCosts) {
        let visible = self.visible;
        for cost in costs.entries() {
            let (label, name, grant) = match cost {
                AnnouncedCost::Printed { .. } | AnnouncedCost::Splice { .. } => continue,
                AnnouncedCost::Casualty(grant) => (field::CASUALTY_GRANTOR, "Casualty", grant),
                AnnouncedCost::Conspire(grant) => (field::CONSPIRE_GRANTOR, "Conspire", grant),
            };
            self.object(label, grant.source);
            self.summary(|| {
                let source = Self::focus_label(visible, grant.source);
                format!("{name} from {source}.")
            });
        }
    }

    fn payment(&mut self, payment: &Payment) -> Result<(), AgentError> {
        match &payment.operation {
            Operation::Spell { object, cast, .. } => {
                let spell = self.visible.game.announced_spell(*object)?;
                self.object_id(field::PAID_SPELL, *object);
                self.cost_grantors(&spell.announced_costs);
                // Storage keys identify the chosen permission only within the game.
                // The payment already gives its cost. Project a quota source as a
                // viewer-safe object reference, including when it left to pay a cost.
                // The creature tapped for harmonize is a reference for the same reason.
                let harmonize = match cast.harmonize {
                    HarmonizeTap::Creature(creature) => {
                        self.object(field::HARMONIZE_TAP, creature);
                        HarmonizeTap::Unchosen
                    }
                    unpaid => unpaid,
                };
                if let Some(permanent) = cast.emerge {
                    self.object(field::EMERGE_SACRIFICE, permanent);
                }
                self.field(
                    field::CAST_CHOICES,
                    &CastChoices {
                        route: None,
                        harmonize,
                        emerge: None,
                        x: spell.x,
                        announced_costs: cast.announced_costs.for_copy(),
                        ..cast.clone()
                    },
                );
                if let Some(crate::flow::cast_permission::PlayRoute::Static {
                    source,
                    kind: Some(kind),
                    ..
                }) = cast.route
                {
                    self.object(field::GRANTOR, source);
                    self.field(field::QUOTA_TYPE, &kind);
                }
                if spell.flash_cleanup_sacrifice {
                    self.field(field::SACRIFICE_AT_NEXT_CLEANUP, &true);
                }
                self.spell_modes(&spell.bound.chosen_modes());
                self.field(field::TARGET_CLAUSES, &spell.answers.indices().as_slice());
                self.division(&spell.answers.chosen, &spell.answers.divisions);
                for target in &spell.answers.chosen {
                    self.target(field::TARGET, *target);
                }
            }
            Operation::Activation {
                source,
                ability_index,
                bound,
                answers,
                x,
                ..
            } => {
                match source {
                    ActivationSource::Permanent(id) => {
                        self.target(field::PAID_SOURCE, Target::Permanent(*id))
                    }
                    ActivationSource::Card(card) => {
                        self.object_id(field::PAID_SOURCE, self.visible.game.state.object_of(*card))
                    }
                }
                self.field(field::ABILITY, ability_index);
                self.field(field::X, x);
                self.activation_answers(&bound.chosen_modes(), answers);
                for target in &answers.chosen {
                    self.target(field::TARGET, *target);
                }
            }
        }
        Ok(())
    }

    /// What a payment took, less what the frame of `source` already says.
    /// Its mana is the amounts actually spent to cast (CR 601.2h) and the
    /// effects those units grant. Programs that read producers receive separate
    /// object references. Life paid is an amount. Each object that paid otherwise is a
    /// reference, with what was done to it and the part of the cost it paid
    /// (`shown_contributions`). Departed payers carry their snapshots when the
    /// program reads the objects that paid.
    fn receipt(
        &mut self,
        spent: &PaymentReceipt,
        source: Option<ObjectId>,
        pending: bool,
        reads_paid: impl FnOnce() -> bool,
    ) {
        if !spent.mana().is_empty() {
            self.mana_spent(spent);
        }
        if spent.life() > 0 {
            self.field(field::LIFE_PAID, &spent.life());
            self.summary(|| format!("Life paid: {}.", spent.life()));
        }
        if let Some(keyword) = spent.cast_keyword() {
            self.field(field::CAST_WITH, &keyword);
            self.summary(|| format!("Cast with {}.", keyword.note()));
        }
        let mut shown = shown_contributions(spent, source).peekable();
        if shown.peek().is_none() {
            return;
        }
        let reads_paid = reads_paid();
        for paid in shown {
            let visible = self.visible;
            self.field_with_note(field::CONTRIBUTION, &(paid.how, paid.toward), || {
                contribution_phrase(visible, paid, pending)
            });
            self.reference(field::PAID_BY, self.visible.reference(paid.object));
            if reads_paid {
                self.retained_object(paid.object);
            }
        }
        let visible = self.visible;
        self.summary(|| {
            let paid: Vec<_> = shown_contributions(spent, source)
                .map(|paid| contribution_phrase(visible, paid, pending))
                .collect();
            format!("Paid with: {}.", paid.join("; "))
        });
    }

    fn announced_receipt(&mut self, payment: &Payment) -> Result<(), AgentError> {
        let game = self.visible.game;
        let spell = match &payment.operation {
            Operation::Spell { object, .. } => Some(game.announced_spell(*object)?),
            Operation::Activation { .. } => None,
        };
        self.receipt(
            &payment.receipt,
            None,
            payment.stage != CostStage::ChosenCostsMade,
            || match &payment.operation {
                Operation::Spell { .. } => spell
                    .is_some_and(|spell| spell.bound.context_reads().reads(ContextMask::PAID_COST)),
                Operation::Activation { bound, .. } => {
                    bound.context_reads().reads(ContextMask::PAID_COST)
                }
            },
        );
        Ok(())
    }

    fn mana_spent(&mut self, spent: &PaymentReceipt) {
        let facts = ManaSpent::of(spent);
        self.field(field::MANA_SPENT, &facts);
        self.summary(|| {
            let mana = mana_description(&Mana {
                mana: facts.amounts,
                ..Default::default()
            });
            let sources = spent
                .mana_sources()
                .iter()
                .filter_map(|origin| default_content_pack().definition(origin.definition))
                .map(|definition| definition.printed.name.as_str())
                .collect::<Vec<_>>();
            let mut text = format!("Mana spent to cast: {mana}");
            if !sources.is_empty() {
                text.push_str(&format!(" (from {})", sources.join(", ")));
            }
            if facts.entry_counters > 0 {
                text.push_str(&format!(
                    "; it enters with {} additional +1/+1 counter(s)",
                    facts.entry_counters
                ));
            }
            for keyword in &facts.gains {
                text.push_str(&format!(
                    "; it gains {} until end of turn",
                    keyword.printed()
                ));
            }
            if facts.cant_be_countered {
                text.push_str("; the spell can't be countered");
            }
            if facts.copies > 0 {
                text.push_str(&format!("; that mana copies it {} time(s)", facts.copies));
            }
            text + "."
        });
    }

    fn paid_summary(&mut self) {
        self.summary(|| {
            "Paid costs stay committed; finish the announcement after these choices.".into()
        });
    }

    fn lki(&mut self, lki: &PermanentLki, source: CharacteristicSource<'_>) {
        if !self.first_object_read(lki.object) {
            return;
        }
        let reference = self.visible.reference(lki.object);
        self.reference(field::PRE_EVENT_OBJECT, reference);
        // While the exact object still has this view, its ordinary object row
        // and catalog already carry the snapshot. After departure or a changed
        // view, retain the non-identity facts explicitly.
        if self
            .visible
            .game
            .snapshot_current_permanent(lki.object)
            .as_ref()
            == Some(lki)
        {
            self.text_field(field::SNAPSHOT, field::CURRENT_CHARACTERISTICS);
            return;
        }
        self.summary(|| {
            let combat = if lki.battlefield.attacking {
                ", attacking"
            } else if lki.battlefield.in_combat {
                ", blocking"
            } else {
                ""
            };
            let mut facts = keyword_and_counter_facts(&lki.keywords, &lki.counters).join(", ");
            if !facts.is_empty() {
                facts.insert_str(0, "; ");
            }
            format!(
                "Last known {}{combat}: power {}, toughness {}{facts}.",
                Self::label(reference),
                lki.power,
                lki.toughness,
            )
        });
        if lki.was_land() {
            self.field(field::LAST_KNOWN_LAND, &true);
        }
        if lki.was_creature() {
            self.field(field::LAST_KNOWN_CREATURE, &true);
        }
        if lki.battlefield.attacking {
            self.field(field::LAST_KNOWN_ATTACKING, &true);
        }
        if lki.battlefield.in_combat {
            self.field(field::LAST_KNOWN_IN_COMBAT, &true);
        }
        if lki.battlefield.tapped {
            self.field(field::LAST_KNOWN_TAPPED, &true);
        }
        if lki.saddled {
            self.field(field::LAST_KNOWN_SADDLED, &true);
        }
        if lki
            .battlefield
            .entered_this_turn(self.visible.game.state.turn.turn_number)
        {
            self.field(field::LAST_KNOWN_ENTERED_THIS_TURN, &true);
        }
        if let Some(attached) = lki.attached_to {
            self.attachment_reference(field::LAST_KNOWN_ATTACHMENT, attached);
        }
        self.field(field::LAST_KNOWN_DEFINITION, &lki.definition_id);
        if let Some(values) = &lki.copiable {
            self.copiable_values(values, &[], reference.definition.map(CardDefId));
            self.note(|| format!("Last copiable form: {}.", values.definition.name));
        }
        match source {
            CharacteristicSource::Fresh => self.write_characteristics(lki, None),
            CharacteristicSource::Move(departure) => {
                let cached = departure
                    .characteristics
                    .get_or_init(|| Box::new(EncodedCharacteristics::new(lki)));
                self.write_characteristics(lki, (cached.source == *lki).then_some(cached));
            }
            CharacteristicSource::Target => {
                // Trigger targets recur across ordering, targeting and priority.
                // Slots repeat across games and forks. Only full snapshot
                // equality permits sharing the viewer-independent tokens.
                const SLOTS: usize = 32;
                thread_local! {
                    static TARGETS: std::cell::RefCell<Vec<Option<EncodedCharacteristics>>> =
                        std::cell::RefCell::new((0..SLOTS).map(|_| None).collect());
                }
                TARGETS.with_borrow_mut(|targets| {
                    let entry = &mut targets[lki.permanent.0 % SLOTS];
                    if entry.as_ref().is_none_or(|cached| cached.source != *lki) {
                        *entry = Some(EncodedCharacteristics::new(lki));
                    }
                    self.write_characteristics(lki, entry.as_ref());
                });
            }
        }
    }

    fn write_characteristics(
        &mut self,
        lki: &PermanentLki,
        cached: Option<&EncodedCharacteristics>,
    ) {
        const FIELD: ExecutionField = field::LAST_KNOWN_CHARACTERISTICS;
        if let Some(cached) = cached {
            debug_assert_eq!(cached.tokens, EncodedCharacteristics::encode(lki));
            self.field_name(FIELD);
            self.tokens.append_rules_tokens(&cached.tokens);
            self.note(|| format!("{FIELD}: {}", lki_characteristics_description(lki)));
            return;
        }
        self.field_with_note(FIELD, &characteristic_values(lki), || {
            lki_characteristics_description(lki)
        });
    }

    fn copiable_values(
        &mut self,
        values: &CopiableValues,
        extra_exceptions: &[CopyException],
        shown_referenced: Option<CardDefId>,
    ) {
        let catalog_row = default_content_pack().catalog_copiable_row(values);
        if let Some(id) = catalog_row
            .or(values.definition_id)
            .filter(|id| Some(*id) != shown_referenced)
        {
            self.reference(
                field::COPY_DEFINITION,
                VisibleReference::definition(Some(id)),
            );
        }
        if catalog_row.is_none() {
            self.tokens
                .append_copiable_definition(values)
                .expect("copiable definition tokens");
        }
        if let Some(faces) = values
            .faces
            .as_ref()
            .filter(|faces| faces.orientation == crate::state::game_object::Orientation::Back)
        {
            let (front, _) = &faces.front;
            self.reference(
                field::COPY_FRONT_FACE,
                VisibleReference::definition(Some(*front)),
            );
        }
        if values.copy_overrides_faces {
            self.field(field::COPY_OVERRIDES_FACES, &true);
        }
        // The full definition already includes the inherited exceptions.
        let inherited = catalog_row
            .and(values.copy.as_ref())
            .map_or(&[][..], |copy| copy.exceptions.as_slice());
        let exceptions: Vec<_> = inherited.iter().chain(extra_exceptions).collect();
        if !exceptions.is_empty() {
            self.field(field::COPY_EXCEPTIONS, &exceptions);
        }
    }

    fn entry(&mut self, entry: &ZoneEntry) {
        // ZoneEntry's default terms have no effect. Encode only present terms,
        // preserving the same defaults instead of repeating six zero values
        // for every member of a simultaneous token group.
        if let Some(choice) = &entry.chosen {
            self.field(field::CHOSEN_ON_ENTRY, choice);
        }
        if let Some(cause) = entry.discard {
            use crate::flow::proposed_event::DiscardCause;
            let (kind, controller) = cause.cause_and_player();
            if let DiscardCause::Effect {
                source: Some(source),
                ..
            } = cause
            {
                self.object(field::DISCARD_SOURCE, source);
            }
            self.field(field::DISCARD_CAUSE, &kind);
            if let Some(player) = controller {
                self.field(field::DISCARD_CONTROLLER, &player);
            }
        }
        if let Some(reveal) = entry.shuffle_library {
            self.field(field::SHUFFLE_LIBRARY_AFTER_MOVE, &reveal);
        }
        if let Some(end) = entry.library_end {
            self.field(field::LIBRARY_END, &end);
        }
        if let Some(zone) = entry.cast_from {
            self.field(field::ENTRY_CAST_FROM, &zone);
        }
        if entry.tapped {
            self.field(field::ENTERS_TAPPED, &true);
        }
        if let Some(attacker) = entry.blocked_attacker {
            self.object(field::ENTERS_BLOCKING, attacker);
        }
        if !entry.counters.is_empty() {
            let counters: Vec<_> = entry.counters.iter().collect();
            self.field(field::ENTRY_COUNTERS, &counters);
        }
        if let Some(entry) = &entry.entry_modifications {
            if !entry.modifications.is_empty() {
                self.field(field::ENTRY_MODIFICATIONS, &entry.modifications);
            }
            if !entry.conditional_counters.is_empty() {
                self.field(
                    field::ENTRY_CONDITIONAL_COUNTERS,
                    &entry.conditional_counters,
                );
            }
        }
        if let Some(spell) = entry.spell.as_ref().filter(|spell| spell.x != 0) {
            self.field(field::ENTRY_X, &spell.x);
        }
        if let Some(controller) = entry.controller {
            self.field(field::ENTRY_CONTROLLER, &controller);
        }
        if entry.is_face_down() {
            self.field(field::ENTERS_FACE_DOWN, &true);
        }
        match entry.face {
            EntryFace::Transformed => self.field(field::ENTERS_TRANSFORMED, &true),
            EntryFace::ModalBack => self.field(field::ENTERS_BACK_FACE_UP, &true),
            EntryFace::Front
            | EntryFace::FaceDown
            | EntryFace::Manifested
            | EntryFace::Cloaked
            | EntryFace::Melded { .. } => {}
        }
        if let Some(attachment) = entry.attached_to {
            self.attachment(field::ENTERS_ATTACHED_TO, attachment);
        }
        if let Some(subject) = entry
            .attack_target
            .and_then(|t| self.visible.game.attack_target_subject(t))
        {
            self.target(field::ATTACKED_DEFENDER, subject);
        }
    }

    fn batch(&mut self, batch: &EventBatch) {
        self.field_with_note(field::BATCH, &(batch.cursor, batch.events.len()), || {
            format!(
                "{} proposed events; {} replacements completed",
                batch.events.len(),
                batch.cursor,
            )
        });
        for pending in batch.events.iter() {
            self.field(field::EVENT_ORDINAL, &pending.ordinal);
            match &pending.event {
                ProposedEvent::Damage {
                    source,
                    target,
                    amount,
                    combat,
                    cant_be_prevented,
                } => {
                    if *cant_be_prevented {
                        self.field_tokens(field::DAMAGE, &(amount, combat, cant_be_prevented));
                        self.note(|| "This damage can’t be prevented".into());
                    } else {
                        self.field_tokens(field::DAMAGE, &(amount, combat));
                    }
                    if let Some(source) = source {
                        self.object(field::DAMAGE_SOURCE, *source);
                    }
                    match target {
                        ProposedDamageTarget::Player(player) => {
                            self.field(field::DAMAGED_PLAYER, player)
                        }
                        ProposedDamageTarget::Object(object) => {
                            self.object(field::DAMAGE_TARGET, *object)
                        }
                    }
                    self.note(|| {
                        format!(
                            "Proposed {}damage: {amount}",
                            if *combat { "combat " } else { "" }
                        )
                    });
                }
                ProposedEvent::PlayerCounterChange {
                    player,
                    kind,
                    delta,
                    ..
                } => {
                    self.field_with_note(
                        field::PLAYER_COUNTER_PLACEMENT,
                        &(player, kind, delta),
                        || {
                            let counters = counted_counters(*kind, i64::from(*delta));
                            format!("{} receives {counters}", player.note())
                        },
                    );
                }
                ProposedEvent::LifeChange { player, delta, .. } => {
                    self.field_with_note(field::LIFE_CHANGE, &(player, delta), || {
                        format!("{} {delta:+}", player.note())
                    });
                }
                ProposedEvent::Draw { player, draw_step } => {
                    self.field_with_note(field::DRAW, &(player, draw_step), || {
                        let step = if *draw_step {
                            " in their draw step"
                        } else {
                            ""
                        };
                        format!("{} draws a card{step}", player.note())
                    });
                    self.summary(|| format!("Pending: player {} draws a card.", player.0));
                }
                ProposedEvent::BeginTurn(next) => {
                    let (field, turn) = if next.extra {
                        (field::BEGIN_EXTRA_TURN, "an extra turn")
                    } else {
                        (field::BEGIN_TURN, "a turn")
                    };
                    let player = &next.player;
                    self.field_with_note(field, player, || {
                        format!("{} begins {turn}", player.note())
                    });
                    self.summary(|| format!("Pending: player {} begins {turn}.", player.0));
                }
                ProposedEvent::Mill { player, count } => {
                    self.field_with_note(field::MILL, &(player, count), || {
                        format!("{} mills {count}", player.note())
                    });
                    self.summary(|| {
                        let noun = if *count == 1 { "card" } else { "cards" };
                        format!("Pending: player {} mills {count} {noun}.", player.0)
                    });
                }
                ProposedEvent::Explore {
                    explorer,
                    controller,
                } => {
                    self.object(field::EXPLORING_CREATURE, *explorer);
                    self.field(field::EXPLORE, &controller);
                    let visible = self.visible;
                    self.summary(|| {
                        format!(
                            "Pending: {} explores.",
                            Self::label(visible.reference(*explorer))
                        )
                    });
                }
                ProposedEvent::Connive {
                    count,
                    conniver,
                    controller,
                } => {
                    self.object(field::CONNIVING_CREATURE, *conniver);
                    self.field(field::CONNIVE, &controller);
                    self.connive_count(*count);
                    let visible = self.visible;
                    self.summary(|| {
                        format!(
                            "Pending: {} connives.",
                            Self::label(visible.reference(*conniver))
                        )
                    });
                }
                ProposedEvent::CounterChange {
                    provenance,
                    target,
                    kind,
                    delta,
                    by,
                } => {
                    self.object(field::COUNTER_RECIPIENT, *target);
                    self.field_with_note(
                        field::COUNTER_PLACEMENT,
                        &(kind, delta, by, provenance),
                        || {
                            format!(
                                "{}; placed by {}; cause: {}; modified by a replacement: {}{}",
                                counted_counters(*kind, i64::from(*delta)),
                                by.note(),
                                provenance.cause.note(),
                                provenance.replaced,
                                if provenance.training {
                                    "; training"
                                } else {
                                    ""
                                },
                            )
                        },
                    );
                    let visible = self.visible;
                    self.summary(|| format!("Pending: put {} on {}. No counters in this group are committed until replacement choices finish.", counted_counters(*kind, i64::from(*delta)), Self::label(visible.reference(*target))));
                }
                ProposedEvent::ZoneMove {
                    object_id,
                    from,
                    to,
                    entry,
                } => {
                    if from.is_some() {
                        self.object(field::MOVING_OBJECT, *object_id);
                    } else {
                        self.reference(
                            field::ENTERING_DEFINITION,
                            VisibleReference {
                                definition: self
                                    .visible
                                    .game
                                    .state
                                    .entry_object(*object_id)
                                    .definition_id
                                    .catalog_id()
                                    .map(|id| id.0),
                                ..Default::default()
                            },
                        );
                    }
                    self.field_with_note(field::ZONE_MOVE, &(from, to), || {
                        let from = from.map_or_else(|| "nowhere".into(), |zone| zone.note());
                        format!("{from} to {}", to.note())
                    });
                    self.entry(entry);
                }
                ProposedEvent::CreateTokens {
                    definition,
                    controller,
                    count,
                    added,
                    entry,
                } => {
                    self.field_with_note(field::CREATE_TOKENS, &(controller, count), || {
                        format!("{count} for {}", controller.note())
                    });
                    self.entry(entry);
                    let attacking = self.visible.game.tokens_enter_attacking(
                        &batch.binding,
                        *controller,
                        entry,
                    );
                    match definition.as_ref() {
                        TokenSource::Registered { key, .. } => {
                            let content = default_content_pack();
                            self.reference(
                                field::TOKEN_DEFINITION,
                                VisibleReference {
                                    definition: content.token_id(key).map(|id| id.0),
                                    ..Default::default()
                                },
                            );
                            self.summary(|| {
                                format!(
                                    "Pending: {}.",
                                    pending_tokens_description(
                                        *count,
                                        &content.token_noun(key),
                                        entry,
                                        attacking,
                                    )
                                )
                            });
                        }
                        TokenSource::Copy { values, exceptions } => {
                            self.copiable_values(values, exceptions, None);
                            self.summary(|| {
                                format!(
                                    "Pending: {}.",
                                    token_copies_description(
                                        *count,
                                        &values.definition.name,
                                        exceptions,
                                    )
                                )
                            });
                            self.note(|| {
                                token_copies_description(
                                    *count,
                                    &values.definition.name,
                                    exceptions,
                                )
                            });
                        }
                    }
                    // Tokens a replacement adds to this creation (CR 614.1a).
                    for (extra, extra_count) in added
                        .as_deref()
                        .into_iter()
                        .flatten()
                        .filter(|(_, n)| *n > 0)
                    {
                        let TokenSource::Registered { key, .. } = extra else {
                            continue;
                        };
                        let content = default_content_pack();
                        self.reference(
                            field::ADDED_TOKEN_DEFINITION,
                            VisibleReference {
                                definition: content.token_id(key).map(|id| id.0),
                                ..Default::default()
                            },
                        );
                        self.field(field::ADDED_TOKENS, extra_count);
                        self.summary(|| {
                            format!(
                                "Also creating: {}.",
                                pending_tokens_description(
                                    *extra_count,
                                    &content.token_noun(key),
                                    entry,
                                    attacking,
                                )
                            )
                        });
                    }
                }
                ProposedEvent::Destroy {
                    target,
                    cause,
                    cant_regenerate,
                } => {
                    self.object(field::PENDING_DESTRUCTION, *target);
                    self.field(field::DESTRUCTION_CAUSE, cause);
                    if *cant_regenerate {
                        self.field(field::CANT_BE_REGENERATED, cant_regenerate);
                    }
                    let visible = self.visible;
                    self.summary(|| {
                        format!(
                            "Pending: {} would be destroyed.",
                            Self::label(visible.reference(*target))
                        )
                    });
                }
                ProposedEvent::Sacrifice { .. } => unreachable!("normalized batch"),
            }
            if let Some((object_id, controller)) = pending.sacrifice {
                self.object_id(field::SACRIFICED_OBJECT, object_id);
                self.field(field::SACRIFICING_PLAYER, &controller);
            }
            // One ordered rules record per identity, reusing visible source
            // slots. Empty means no replacement has applied; it needs no tokens.
            if !pending.applied.is_empty() {
                let applied: Vec<_> = pending
                    .applied
                    .iter()
                    .map(|identity| {
                        let source = self.reference_slot(self.visible.reference(identity.source));
                        (source, identity.definition_index, identity.static_ability)
                    })
                    .collect();
                self.field_with_note(field::APPLIED_REPLACEMENTS, &applied, || {
                    let sources: Vec<_> = applied
                        .iter()
                        .map(|(slot, ..)| format!("E{slot}"))
                        .collect();
                    format!("from {}", sources.join(", "))
                });
            }
            if pending.extras().riot_owed > 0 {
                self.field(field::RIOT_CHOICES_REMAINING, &pending.extras().riot_owed);
            }
            for &(kind, count) in pending.extras().copy_counters.iter().flat_map(|c| c.iter()) {
                self.field_with_note(field::COPY_ENTRY_COUNTERS, &(kind, count), || {
                    counted_counters(kind, count as i64)
                });
            }
        }
        match &batch.binding {
            EventBinding::Monstrosity { permanents, amount } => {
                self.field(
                    field::BIND_RESULT,
                    &EventBinding::Monstrosity {
                        permanents: Vec::new(),
                        amount: *amount,
                    },
                );
                self.object_id_fields(field::COUNTER_RECIPIENT, permanents);
            }
            EventBinding::Countered { by, .. } => {
                self.field(
                    field::BIND_RESULT,
                    &EventBinding::Countered {
                        by: None,
                        exiled: Vec::new(),
                    },
                );
                if let Some(source) = by {
                    self.object(field::COUNTERED_BY, *source);
                }
            }
            EventBinding::Moved {
                holder,
                reordered: _,
                linked,
                shuffle,
                library_end,
                reveal,
                attacking,
            } => {
                self.field_with_note(field::BIND_MOVED, &(shuffle, library_end, reveal), || {
                    format!(
                        "shuffle: {shuffle}; library end: {}; reveal: {reveal}",
                        library_end.note()
                    )
                });
                match attacking {
                    None => {}
                    Some(crate::flow::proposed_event::AttackingDestination::AnyDefender) => {
                        self.field(field::BIND_MOVED_ATTACKING, &true);
                    }
                    Some(crate::flow::proposed_event::AttackingDestination::Player(player)) => {
                        self.field(field::BIND_MOVED_ATTACKING, &true);
                        self.field(field::BIND_MOVED_ATTACKING_PLAYER, player);
                    }
                }
                if let Some(holder) = holder {
                    self.field_with_note(
                        field::LINKED_RETURN,
                        &(
                            crate::state::ability::LinkedExile::UntilOpponentBecomesMonarch,
                            holder,
                        ),
                        || format!("until an opponent of {} becomes the monarch", holder.note()),
                    );
                } else if let Some((linked_source, linked_exile)) = linked {
                    self.object(field::LINKED_SOURCE, linked_source.creator);
                    self.field(
                        field::LINKED_RETURN,
                        &(*linked_exile == crate::state::ability::LinkedExile::UntilSourceLeaves),
                    );
                    self.field(
                        field::LINKED_CHAMPION,
                        &(*linked_exile == crate::state::ability::LinkedExile::Champion),
                    );
                }
            }
            EventBinding::ExileLinked {
                actor,
                grantee,
                source,
                until,
                terms,
            } => {
                let rules = EventBinding::ExileLinked {
                    actor: *actor,
                    grantee: *grantee,
                    source: None,
                    until: *until,
                    terms: terms.clone(),
                };
                self.field(field::BIND_RESULT, &rules);
                if let Some(source) = source {
                    self.object(field::LINKED_SOURCE, *source);
                }
            }
            EventBinding::Exploit { exploiter } => {
                self.object(field::EXPLOITER, *exploiter);
            }
            EventBinding::Draw {
                owed,
                start,
                applied,
            } => {
                let rules = EventBinding::Draw {
                    owed: owed.clone(),
                    start: *start,
                    applied: Vec::new(),
                };
                self.field(field::BIND_RESULT, &rules);
                if !applied.is_empty() {
                    let applied: Vec<_> = applied
                        .iter()
                        .map(|(player, identity)| {
                            let source =
                                self.reference_slot(self.visible.reference(identity.source));
                            (
                                *player,
                                source,
                                identity.definition_index,
                                identity.static_ability,
                            )
                        })
                        .collect();
                    self.field_with_note(field::APPLIED_REPLACEMENTS, &applied, || {
                        let sources: Vec<_> = applied
                            .iter()
                            .map(|(player, slot, ..)| format!("E{slot} for {}", player.note()))
                            .collect();
                        format!("from {}", sources.join(", "))
                    });
                }
            }
            // These variants contain only rules values and player identities.
            binding => self.field(field::BIND_RESULT, binding),
        }
        self.field(field::END_BATCH, &true);
    }
}

/// A receipt's rule-read mana facts, under the names their tokens have: the
/// amounts by color and what the units' spend riders did. Producers are
/// separate object references where the program reads them.
#[derive(Debug, Serialize)]
pub(crate) struct ManaSpent {
    pub(crate) amounts: [u8; 6],
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    pub(crate) entry_counters: u8,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) gains: Vec<crate::state::card::Keyword>,
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    pub(crate) copies: u8,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) cant_be_countered: bool,
}

impl ManaSpent {
    pub(crate) fn of(spent: &PaymentReceipt) -> Self {
        Self {
            amounts: spent.amounts(),
            entry_counters: spent.entry_counters(),
            gains: spent.keywords_gained().iter().collect(),
            copies: spent.copy_triggers().count() as u8,
            cant_be_countered: spent.spell_cant_be_countered(),
        }
    }
}

/// What one object did toward a cost, as `viewer` may name it: "tapped Gray
/// Ogre to crew". A departed object is named by what it last was. A chosen
/// sacrifice, return to hand, or graveyard exile is carried out as the payment
/// completes (CR 601.2h). The phrase reports the reservation while the object
/// is still in its original zone.
pub(crate) fn contribution_phrase(
    visible: &View<'_>,
    paid: &Contribution,
    counters_pending: bool,
) -> String {
    let how = match paid.how {
        How::Tapped => "tapped",
        How::Sacrificed => "sacrificed",
        How::Exiled => "exiled",
        How::Discarded => "discarded",
        How::Returned => "returned",
        How::Beheld => "beheld",
        How::Revealed => "revealed",
        How::Chosen => "chosen",
        How::Blighted => "blighted",
        How::Exerted => "exerted",
        How::Unattached => "unattached",
        How::LibraryBottom => "put on the bottom of the library",
        How::CounterRemoved(kind) => {
            let kind = counter_description(kind);
            let object = Projection::label(visible.reference(paid.object));
            return if counters_pending {
                format!("{object}, {kind} counter removed when the payment completes")
            } else {
                format!("removed a {kind} counter from {object}")
            };
        }
    };
    let toward = match paid.toward {
        Toward::Printed => "",
        Toward::Waterbend => " to waterbend",
        Toward::Crew => " to crew",
        Toward::Saddle => " to saddle",
        Toward::Alternative => " instead of paying mana",
        Toward::Convoke => " to convoke",
        Toward::Improvise => " to improvise",
        Toward::TapCreatureForMana => " for mana",
        Toward::Teamwork => " to teamwork",
        Toward::Craft => " to craft",
        Toward::Delve => " to delve",
        Toward::Bargain => " to bargain",
        Toward::Casualty => " for casualty",
        Toward::Forage => " to forage",
        Toward::GraveyardExile | Toward::LinkedGraveyardExile => " from your graveyard",
        Toward::Station => " to station",
        Toward::LinkedExile => " to be exiled with this",
        Toward::Conspire => " to conspire",
        Toward::BeamMeUp => " to be beamed up",
        Toward::Ninjutsu => " to ninjutsu",
        Toward::Harmonize => " to harmonize",
        Toward::HandExile => " from hand",
        Toward::Emerge => " to emerge",
    };
    let game = visible.game;
    let object = if paid.how == How::Exiled {
        game.paid_appearance(paid.object, paid.how)
            .unwrap_or(paid.object)
    } else {
        paid.object
    };
    let object = Projection::label(visible.reference(object));
    let pending = game.state.live(paid.object).is_some();
    if matches!(paid.how, How::Sacrificed | How::Returned) && pending {
        let how = if paid.how == How::Returned {
            "returned to its owner's hand"
        } else {
            how
        };
        format!("{object}, {how}{toward} when the payment completes")
    } else if paid.how == How::Exiled
        && pending
        && matches!(
            game.state.zones.zone_of(paid.object),
            Some(
                crate::state::zone::ZoneType::Graveyard | crate::state::zone::ZoneType::Battlefield
            )
        )
    {
        format!("{object}, chosen for exile{toward}")
    } else {
        format!("{how} {object}{toward}")
    }
}

/// One unit of mana spent toward a cost, as `viewer` may name its source:
/// "{G} from Forest". A unit no object produced has no source to name.
pub(crate) fn spent_mana_phrase(visible: &View<'_>, unit: &SpentMana) -> String {
    let mut amounts = [0; 6];
    amounts[unit.color as usize] = 1;
    let mana = mana_description(&Mana {
        mana: amounts,
        ..Default::default()
    });
    match unit.source {
        Some(origin) => format!(
            "{mana} from {}",
            Projection::label(visible.reference(origin.object))
        ),
        None => mana,
    }
}

/// The contributions a frame of `source` shows. The receipt keeps everything
/// paid; the frame omits its own source paying its own printed cost (its
/// {T}, "sacrifice this", "discard this"), which the frame's ability already
/// states. Every other object is shown, and so is the source when it paid
/// under a keyword.
fn shown_contributions(
    spent: &PaymentReceipt,
    source: Option<ObjectId>,
) -> impl Iterator<Item = &Contribution> {
    spent.contributions().iter().filter(move |paid| {
        matches!(paid.how, How::CounterRemoved(_))
            || paid.toward != Toward::Printed
            || Some(paid.object) != source
    })
}

/// Hide the source's own printed cost and mana no rule reads, unless
/// another contribution or spend effect makes the receipt visible.
fn receipt_matters(
    spent: &PaymentReceipt,
    source: Option<ObjectId>,
    reads_mana: impl FnOnce() -> bool,
) -> bool {
    !spent.is_empty()
        && (spent.mana().iter().any(|unit| unit.effect.is_some())
            || shown_contributions(spent, source).next().is_some()
            || spent.life() > 0
            || spent.cast_keyword().is_some()
            || reads_mana())
}

/// Project the outstanding cost and committed payment onto its announcement frame.
fn project_pending_payment(
    out: &mut Projection<'_, '_>,
    payment: &Payment,
) -> Result<(), AgentError> {
    match &payment.operation {
        Operation::Spell { object, .. } => {
            let spell = out.visible.game.announced_spell(*object)?;
            out.cost_grantors(&spell.announced_costs);
            out.division(&spell.answers.chosen, &spell.answers.divisions);
        }
        Operation::Activation { answers, bound, .. } => {
            out.activation_answers(&bound.chosen_modes(), answers)
        }
    }
    let required = payment.owed.first();
    match required {
        Some(CostComponent::RemoveCounters { remaining, .. }) => {
            out.field(field::COUNTERS_REMAINING, remaining);
            out.summary(|| match remaining {
                1 => "1 counter left to remove.".into(),
                n => format!("{n} counters left to remove."),
            });
        }
        Some(CostComponent::TapPower { selected, .. }) => {
            out.object_ids(field::CREATURES_CHOSEN_TO_TAP, selected);
        }
        _ => {}
    }
    match payment.reserved_remaining() {
        Some((How::Sacrificed, count)) => {
            out.field(field::SACRIFICES_REMAINING, &count);
            out.summary(|| format!("{count} still to sacrifice."));
        }
        Some((How::Returned, count)) => {
            out.field(field::RETURNS_REMAINING, &count);
            out.summary(|| format!("{count} still to return to hand."));
        }
        _ => {}
    }
    // Chosen graveyard cards are reserved until the payment completes.
    let exiles = match required {
        Some(CostComponent::ExileFromGraveyard { remaining, .. }) => Some(*remaining),
        Some(CostComponent::Forage { exiled, .. }) if *exiled > 0 => {
            Some(crate::flow::payment::FORAGE_CARDS - exiled)
        }
        _ => None,
    };
    if let Some(remaining) = exiles {
        out.field(field::CARDS_TO_EXILE_REMAINING, &remaining);
        out.summary(|| match remaining {
            1 => "1 more graveyard card to choose; chosen cards are exiled together.".into(),
            n => format!("{n} more graveyard cards to choose; chosen cards are exiled together."),
        });
    }
    if let Some(cost @ CostComponent::DiscardMatching(predicate)) = required {
        out.field(field::DISCARD_COST, cost);
        out.summary(|| {
            format!(
                "Discard a {} to pay.",
                super::ability_description::predicate_description(predicate, "card")
            )
        });
    }
    out.announced_receipt(payment)?;
    Ok(())
}

impl Game {
    /// The headers already encode which parts of the game this viewer can see
    /// and their order. Each frame carries the last-known facts it reads.
    pub(crate) fn project_effect_execution(
        &self,
        visible: &View<'_>,
        frames: &mut [ContinuationFrame],
        text: bool,
    ) -> Result<(), AgentError> {
        let mut stack = self.state.stack_objects.iter().rev();
        let mut triggers = self.viewer_pending_triggers(visible.viewer);
        let mut parts = self.resolution_continuation().into_iter();
        for frame in frames {
            let mut out = Projection::new(visible, text);
            if frame.trigger_damage > 0 {
                out.field(field::DAMAGEEVENT_AMOUNT, &frame.trigger_damage);
            }
            match frame.kind {
                kind::SPELL..=kind::TRIGGERED_ABILITY => {
                    let object = stack.next().expect("stack frame has an object");
                    project_stack_object(&mut out, object);
                }
                kind::ANNOUNCEMENT => self.project_announcement(&mut out)?,
                kind::RESOLUTION | kind::OBLIGATION => {
                    match parts.next().expect("suspended frame has retained work") {
                        ResolutionRef::Frame(effect) => {
                            debug_assert_eq!(frame.kind, kind::RESOLUTION);
                            project_frame(&mut out, effect, parts.as_slice())?;
                        }
                        ResolutionRef::Decision(decision) => {
                            debug_assert_eq!(frame.kind, kind::OBLIGATION);
                            project_decision(&mut out, decision)?;
                        }
                    }
                }
                kind::WAITING_TRIGGER | kind::PLACING_TRIGGER => {
                    let trigger = triggers
                        .next()
                        .expect("trigger frame has a pending trigger");
                    project_pending_trigger(&mut out, trigger);
                }
                _ => continue,
            }
            out.finish(frame);
        }
        Ok(())
    }

    /// The pending work the chooser's decision context reads out: each damage
    /// amount a trigger fired on, then each retained effect's plain-language
    /// summary, both in stack, caller, announcement, suspension and trigger
    /// placement order.
    pub(crate) fn pending_lines(&self, visible: &View<'_>) -> Result<Vec<String>, AgentError> {
        let mut amounts = Vec::new();
        let mut summaries = Vec::new();
        let mut triggered = |definition: Option<u32>, amount: i32| {
            if amount > 0 {
                let name = definition
                    .and_then(|id| default_content_pack().definition(CardDefId(id)))
                    .map_or("This ability", |card| card.name.as_str());
                amounts.push(format!("{name} triggered on an event amount of {amount}."));
            }
        };
        let mut retain = |out: Projection<'_, '_>| {
            summaries.extend(out.text.into_iter().flat_map(|text| text.summary));
        };
        for object in self.state.stack_objects.iter().rev() {
            if let StackObject::TriggeredAbility(ability) = object {
                let definition = object
                    .source_definition_id()
                    .and_then(|id| id.catalog_id())
                    .map(|id| id.0)
                    .or_else(|| visible.reference(ability.source_ref()?).definition);
                triggered(definition, ability.triggering_amount);
            }
            let mut out = Projection::new(visible, true);
            project_stack_object(&mut out, object);
            retain(out);
        }
        // A miracle reveal's instruction says it all; its own frame would
        // word it as a payment.
        let miracle = self.pending_miracle_cost();
        let parts = self.resolution_continuation();
        let announced_at = self
            .state
            .cast_caller
            .as_ref()
            .map_or(0, |caller| caller.continuation().len());
        for index in 0..=parts.len() {
            if index == announced_at {
                let mut out = Projection::new(visible, true);
                self.project_announcement(&mut out)?;
                retain(out);
            }
            let Some(&part) = parts.get(index) else {
                continue;
            };
            let mut out = Projection::new(visible, true);
            match part {
                ResolutionRef::Frame(effect) => {
                    triggered(
                        visible.effect_source_reference(effect.frame).definition,
                        effect.env.triggering_amount,
                    );
                    project_frame(&mut out, effect, &parts[index + 1..])?;
                }
                ResolutionRef::Decision(decision) if miracle.is_none() => {
                    project_decision(&mut out, decision)?
                }
                ResolutionRef::Decision(_) => {}
            }
            retain(out);
        }
        for trigger in self.viewer_pending_triggers(visible.viewer) {
            triggered(
                self.pending_trigger_definition(trigger)
                    .catalog_id()
                    .map(|id| id.0),
                trigger.triggering_amount,
            );
            let mut out = Projection::new(visible, true);
            project_pending_trigger(&mut out, trigger);
            retain(out);
        }
        amounts.append(&mut summaries);
        Ok(amounts)
    }

    fn project_announcement(&self, out: &mut Projection<'_, '_>) -> Result<(), AgentError> {
        let modes: &[usize] = match &self.pending_choice {
            Some(PendingChoice::ChooseTargets { targeting, .. }) => &targeting.bound.chosen_modes(),
            Some(PendingChoice::ActivatedTarget(t)) => &t.bound.chosen_modes(),
            Some(PendingChoice::ActivationUnattach { bound, .. }) => &bound.chosen_modes(),
            Some(PendingChoice::DivideAmount { parent, .. }) => match parent.as_ref() {
                DivisionParent::Spell(t) => &t.bound.chosen_modes(),
                DivisionParent::Activation(t) => &t.bound.chosen_modes(),
                DivisionParent::Trigger { .. } => &[],
            },
            Some(PendingChoice::Pay { payment, .. }) => {
                return project_pending_payment(out, payment)
            }
            _ => &[],
        };
        if modes.len() > 1 {
            out.spell_modes(modes);
        }
        if let Some(PendingChoice::DivideAmount { parent, .. }) = &self.pending_choice {
            out.division(parent.chosen(), parent.divisions());
        }
        Ok(())
    }

    pub(crate) fn stack_source_power(&self, object: &StackObject) -> Option<i32> {
        self.stack_object_reads(object)
            .reads(ContextMask::SOURCE_POWER)
            .then(|| self.permanent_power_or_lki(object.source_object()?))
            .flatten()
    }

    /// Show the count only for a spell that already has Compleated.
    /// An entry copy choice is still in the future.
    pub(crate) fn stack_compleated_payment(&self, object: &StackObject) -> u8 {
        let StackObject::Spell(spell) = object else {
            return 0;
        };
        let paid = spell.spent.phyrexian_paid_with_life();
        if paid > 0
            && spell_face(&self.state[spell.object], spell.profile)
                .is_some_and(|face| face.keywords.has(crate::state::card::Keyword::Compleated))
        {
            paid
        } else {
            0
        }
    }

    pub(crate) fn stack_additional_count(&self, object: &StackObject) -> Option<(EffectValue, u8)> {
        use crate::state::card::AdditionalCost;
        let (face, costs) = match object {
            StackObject::Spell(spell) if !spell.announced_costs.is_empty() => {
                (&*self.state[spell.object], &spell.announced_costs)
            }
            StackObject::TriggeredAbility(trigger) if !trigger.announced_costs.is_empty() => (
                crate::flow::resolution::stacked_trigger_face(trigger)?,
                &trigger.announced_costs,
            ),
            _ => return None,
        };
        let (slot, cost) = face.counted_additional_cost()?;
        let (_, _, count) = costs.printed().find(|(index, _, _)| *index == slot)?;
        let value = match cost {
            AdditionalCost::Multikicker(_) => EffectValue::TimesKicked,
            AdditionalCost::Squad(_) => {
                EffectValue::TimesAdditionalCostPaid(AdditionalCostKind::Squad)
            }
            _ => return None,
        };
        Some((value, count))
    }

    pub(crate) fn stack_paid_amount(&self, object: &StackObject) -> Option<(EffectValue, i32)> {
        let StackObject::ActivatedAbility(ability) = object else {
            return None;
        };
        let amount = ability.bound.effects().find_map(Effect::paid_cost_amount)?;
        let value = self.paid_cost_value(&amount, ability.controller, &ability.paid);
        Some((amount, value))
    }

    pub(crate) fn stack_object_reads(&self, object: &StackObject) -> ContextMask {
        match object {
            StackObject::ActivatedAbility(ability) => ability.bound.context_reads(),
            StackObject::TriggeredAbility(ability) => {
                crate::flow::resolution::stacked_trigger_reads(ability)
            }
            StackObject::Spell(spell) => spell.bound.context_reads(),
        }
    }
}

pub(crate) fn division_description(
    visible: &View<'_>,
    targets: &[Target],
    divisions: &[i32],
) -> String {
    targets
        .iter()
        .zip(divisions)
        .filter(|(_, amount)| **amount > 0)
        .map(|(target, amount)| {
            let reference = visible.target(*target).reference;
            let name = Projection::label(reference);
            match reference.object {
                Some(id) => format!("{amount} assigned to {name} (object {id})"),
                None => format!("{amount} assigned to {name}"),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Project the payment and any departed object the spell or ability reads.
/// Both text and policy read these same public facts.
fn project_stack_object(out: &mut Projection<'_, '_>, object: &StackObject) {
    let game = out.visible.game;
    out.division(object.targets(), object.target_divisions());
    let context = game.stack_object_reads(object);
    // "The number of soul counters on this artifact" after it was sacrificed
    // to pay the cost: the source's last known information (CR 608.2h).
    if context.reads(ContextMask::SOURCE_LKI) {
        if let Some(source) = object.source_object() {
            out.retained_object(source);
        }
    }
    if let StackObject::TriggeredAbility(ability) = object {
        if let Some(target) = ability
            .context
            .filter(|_| context.reads(ContextMask::TRIGGERING_OBJECT))
        {
            out.retained_target(target, ability.departed.as_deref());
        }
    }
    if let StackObject::Spell(spell) = object {
        if let Some(extra) = spell
            .extra_entry_counters
            .as_deref()
            .filter(|counters| !counters.is_empty())
        {
            let counters: Vec<_> = extra.iter().collect();
            out.field(field::ENTRY_COUNTERS, &counters);
            out.summary(|| format!("Additional entry counters: {}.", counters.note()));
        }
    }
    let source = object.source_object();
    let spent = match object {
        StackObject::Spell(spell) => &spell.spent,
        StackObject::TriggeredAbility(ability) => &ability.spent,
        StackObject::ActivatedAbility(ability) => &ability.paid,
    };
    if receipt_matters(spent, source, || {
        object
            .source_definition_id()
            .and_then(|id| game.spent_mana_read(id, source))
            .is_some()
    }) {
        if context.reads(ContextMask::SPELL_MANA_SOURCES) {
            for origin in spent.mana_sources() {
                out.object(field::PAID_SOURCE, origin.object);
            }
        }
        out.receipt(spent, source, false, || {
            context.reads(ContextMask::PAID_COST)
        });
    }
}

/// Project a pending trigger's departed triggering object, as its
/// stacked ability will (`project_stack_object`).
fn project_pending_trigger(
    out: &mut Projection<'_, '_>,
    trigger: &crate::flow::trigger::PendingTrigger,
) {
    let game = out.visible.game;
    if let Some(target) = trigger.context.filter(|_| {
        game.pending_trigger_rule(trigger)
            .is_some_and(|rule| rule.context_reads().reads(ContextMask::TRIGGERING_OBJECT))
    }) {
        out.retained_target(target, trigger.departed.as_deref());
    }
}

/// Decisions following this frame resume with its receipt up to the next frame.
fn frame_reads_paid_cost(frame: FrameRef<'_>, following: &[ResolutionRef<'_>]) -> bool {
    let paid = |effects: &[Effect]| ContextMask::effects(effects).reads(ContextMask::PAID_COST);
    if ContextMask::effects(frame.remaining()).reads(ContextMask::PAID_COST)
        || frame
            .iteration
            .as_ref()
            .is_some_and(|iteration| paid(&iteration.effects))
    {
        return true;
    }
    for part in following {
        let ResolutionRef::Decision(decision) = part else {
            break;
        };
        if decision.instructions().any(|(_, effects)| paid(effects)) {
            return true;
        }
    }
    false
}

/// Project a suspended effect frame's retained work. `text` additionally
/// renders its description and summaries; the policy occurrence is identical
/// either way.
fn project_frame(
    out: &mut Projection<'_, '_>,
    effect: FrameRef<'_>,
    following: &[ResolutionRef<'_>],
) -> Result<(), AgentError> {
    let game = out.visible.game;
    if effect.actor != effect.env.resolving_controller {
        out.field(
            field::RESOLVING_CONTROLLER,
            &effect.env.resolving_controller,
        );
    }
    // Source/trigger quantities can read departed characteristics after another
    // instruction has suspended. Their definition join alone cannot carry LKI.
    if let Some(source) = effect.source_ref() {
        out.retained_object(source);
    }
    if let Some(target) = effect.env.context {
        out.retained_target(
            target,
            game.frame_departed(effect).map(std::sync::Arc::as_ref),
        );
    }
    if let Some(attached) = effect.env.attached {
        out.retained_object(attached);
    }
    for target in &effect.targets.slots {
        out.retained_target(target.target, None);
    }
    if effect.has_work() {
        let queue = effect.wire_queue();
        out.field_tokens(field::REMAINING_INSTRUCTIONS, &queue);
        if let Some(text) = &mut out.text {
            let note = queue.effects().as_ref().note();
            text.notes
                .push(format!("{}: {note}", field::REMAINING_INSTRUCTIONS));
            text.summary.push(format!("After this choice: {note}"));
        }
    }
    let scope = effect.scope();
    let results = effect.results();
    if scope.selected_revealed
        || scope
            .selected_from
            .as_ref()
            .is_none_or(|source| source.zone != crate::state::zone::ZoneType::Library)
        || out.visible.shares(effect.actor)
    {
        out.objects(field::SELECTED, &scope.selected);
    }
    out.objects(field::MOVED, &results.moved);
    for departure in results.moved_from.iter() {
        if let Some(lki) = out.visible.game.object_lki(departure.object) {
            out.lki(lki, CharacteristicSource::Move(departure));
        }
    }
    for departed in results.departed_pt.iter() {
        out.field(field::POWER_AS_IT_LEFT_THE_GRAVEYARD, &departed.power);
        out.field(
            field::TOUGHNESS_AS_IT_LEFT_THE_GRAVEYARD,
            &departed.toughness,
        );
    }
    out.objects(field::THIS_WAY, &results.this_way);
    out.objects(field::DAMAGED, &results.damaged);
    out.objects(field::CREATED, &scope.created);
    if let Some(army) = results.amassed {
        out.objects(field::AMASSED, &[army]);
    }
    if let Some(source) = &scope.selected_from {
        out.field(field::SELECTION_DOMAIN, source);
    }
    if effect.env.triggering_amount != 0 {
        out.field(field::DAMAGEEVENT_AMOUNT, &effect.env.triggering_amount);
    }
    if results.damage_dealt != 0 {
        out.field(field::DAMAGE_DEALT_THIS_WAY, &results.damage_dealt);
    }
    if results.excess_damage != 0 {
        out.field(field::EXCESS_DAMAGE, &results.excess_damage);
    }
    if let Some(choice) = &scope.chosen_value {
        out.field(field::CHOSEN_RESOLUTION_VALUE, choice.as_ref());
    }
    if scope.accepting.iter().any(|&accepted| accepted) {
        out.field(field::PLAYERS_ACCEPTING, &scope.accepting);
    }
    if results.damaged_players.iter().any(|&damaged| damaged) {
        out.field(field::DAMAGED_PLAYER, &results.damaged_players);
    }
    if let Some(split) = &effect.mana_split {
        out.field_with_note(
            field::CHOSEN_SO_FAR,
            &(split.selected, split.remaining),
            || split.progress(),
        );
    }
    if results.times_paid != 0 {
        out.field(field::PAYMENTS_MADE_THIS_WAY, &results.times_paid);
    }
    if results.cards_drawn != 0 {
        out.field(field::CARDS_DRAWN_THIS_WAY, &results.cards_drawn);
    }
    if results.cards_revealed != 0 {
        out.field(field::CARDS_REVEALED_THIS_WAY, &results.cards_revealed);
    }
    if results.life_lost != 0 {
        out.field(field::LIFE_LOST_THIS_WAY, &results.life_lost);
    }
    if results.counters_removed != 0 {
        out.field(field::COUNTERS_REMOVED_THIS_WAY, &results.counters_removed);
    }
    if results.counters_moved != 0 {
        out.field(field::COUNTERS_MOVED_THIS_WAY, &results.counters_moved);
    }
    if results.surveilled_top != 0 {
        out.field(field::SURVEILLED_ON_TOP, &results.surveilled_top);
    }
    if results.scried_bottom != 0 {
        out.field(field::SCRIED_TO_BOTTOM, &results.scried_bottom);
    }
    if results.countered != 0 {
        out.field(field::COUNTERED_THIS_WAY, &results.countered);
    }
    let source = effect.source();
    let mana_read = source
        .filter(|_| !effect.env.spent.is_empty())
        .and_then(|object| game.observed_source_definition(object))
        .and_then(|id| game.spent_mana_read(id, source));
    if receipt_matters(&effect.env.spent, source, || mana_read.is_some()) {
        if mana_read.is_some_and(|read| read.sources) {
            for origin in effect.env.spent.mana_sources() {
                out.object(field::PAID_SOURCE, origin.object);
            }
        }
        out.receipt(&effect.env.spent, source, false, || {
            frame_reads_paid_cost(effect, following)
        });
    }
    if let Some(player) = effect.env.triggering_player {
        out.field(field::TRIGGERING_PLAYER, &player);
    }
    if let Some(key) = effect.env.ability_key {
        out.field(field::ABILITY, &key.slot.index());
    }
    if let Some(object) = results.chosen {
        out.object(field::CHOSEN_OBJECT, object);
    }
    if let Some(object) = effect.env.grantor {
        out.object(field::GRANTOR, object);
    }
    if let Some(iteration) = &effect.iteration {
        out.field(
            field::REMAINING_ITERATION_SUBJECTS,
            &iteration.remaining.len(),
        );
        for target in &iteration.remaining {
            let requirement = iteration.layout.flat(target.clause).unwrap_or_default();
            out.retained_target(target.target, None);
            out.target(field::REMAINING_TARGET, target.target);
            out.field_with_note(
                field::TARGET_ELIGIBILITY,
                &(requirement, target.legal),
                || {
                    let legal = if target.legal { "legal" } else { "illegal" };
                    format!("clause {} {legal}", requirement + 1)
                },
            );
        }
        out.effects(field::ITERATION_INSTRUCTIONS, &iteration.effects);
    }
    out.return_action(effect)?;
    if let Some(batch) = &effect.batch {
        out.batch(batch);
    }
    Ok(())
}

/// Project a suspended decision's retained progress; see [`project_frame`].
fn project_decision(out: &mut Projection<'_, '_>, decision: &Decision) -> Result<(), AgentError> {
    let visible = out.visible;
    let game = visible.game;
    match decision {
        Decision::ManaSpend {
            player,
            cost,
            spent,
            completion,
        } => {
            out.field(field::MANA_SPENT, &ManaSpent::of(spent));
            out.summary(|| {
                format!(
                    "Mana already spent in this payment: {}.",
                    mana_description(&crate::state::mana::Mana {
                        mana: spent.amounts(),
                        ..Default::default()
                    })
                )
            });
            for (mode, choice) in game.mana_spend_choices(*player, cost).iter().enumerate() {
                out.field(field::MODE, &mode);
                out.field(field::SPENDING_OPTION, &choice.unit);
                if let Some(origin) = game.mana_spend_origin(*player, choice) {
                    out.object(field::PAID_SOURCE, origin.object);
                }
            }
            match completion.as_ref() {
                SpendCompletion::Announced(payment) => {
                    out.payment(payment)?;
                    for permanent in payment
                        .receipt
                        .paid_as(How::Sacrificed)
                        .filter_map(|object| game.state.permanent_of(object))
                    {
                        out.target(
                            field::COST_SACRIFICE,
                            crate::state::game_object::Target::Permanent(permanent),
                        );
                    }
                }
                SpendCompletion::Resolution(payment) => {
                    out.decision_instructions(decision);
                    out.receipt(&payment.receipt, None, true, || false);
                    out.once_each_turn(payment.spends);
                }

                SpendCompletion::Foretell(card)
                | SpendCompletion::Suspend(card)
                | SpendCompletion::Plot(card) => {
                    out.object_id(field::CAST_FROM_HAND, game.state.object_of(*card))
                }
                SpendCompletion::Upfront(_) => {}
            }
        }
        Decision::Vote { waiting, votes, .. } => {
            out.field(field::PLAYERS_STILL_TO_CHOOSE, waiting);
            for vote in votes {
                out.field(field::VOTER, &vote.voter);
                out.object(field::VOTED_FOR, vote.object);
            }
        }
        Decision::SelectObjects {
            pool,
            selected,
            min,
            max,
            walk,
            max_total_mana_value,
            slots,
            ..
        } => {
            if let Some(limit) = max_total_mana_value {
                out.field(field::MAXIMUM_TOTAL_MANA_VALUE, limit);
                out.field(
                    field::REMAINING_TOTAL_MANA_VALUE,
                    &game.remaining_selection_mana_value(*limit, selected),
                );
            }
            if let Some(slots) = slots {
                out.field(field::ONE_CARD_PER_SLOT_SLOTS, &slots.as_ref());
            }
            if decision.library_look().is_some() {
                out.object_ids(field::INSPECTED, pool);
            }
            if let Some(walk) = walk {
                if let Some(card_type) = walk.card_type {
                    out.field(field::CARD_TYPE_TO_CHOOSE, &card_type);
                    out.objects(field::CHOSEN_SO_FAR, &walk.chosen);
                } else if let Some(subtype) = &walk.subtype {
                    out.field(field::SUBTYPE_TO_CHOOSE, &subtype.as_str());
                    out.objects(field::CHOSEN_SO_FAR, &walk.chosen);
                } else {
                    out.objects(field::CHOSEN_BY_EARLIER_PLAYERS, &walk.chosen);
                }
                out.field(field::PLAYERS_STILL_TO_CHOOSE, &walk.waiting);
                if walk.discard_in_place {
                    out.field(field::BIND_RESULT, &EventBinding::ThisWay);
                }
                if let Some(limit) = walk.max_total_power {
                    out.field(field::MAXIMUM_TOTAL_POWER, &limit);
                }
            }
            if !visible.hides_search_picks(decision) {
                out.objects(field::SELECTED_SO_FAR, selected);
            }
            out.field_with_note(field::SELECTION_LIMITS, &(min, max), || {
                format!("at least {min}, at most {max}")
            });
            out.summary(|| {
                format!(
                    "Selected {} of {min}–{max} permitted cards.",
                    selected.len()
                )
            });
            out.decision_instructions(decision);
        }
        Decision::ChooseConniver {
            candidates,
            others,
            count,
            ..
        } => {
            out.connive_count(*count);
            out.objects(field::CHOOSE_THE_NEXT_CONNIVER, candidates);
            out.objects(field::STILL_TO_CONNIVE, others);
        }
        Decision::OrderMeldedCards { cards, .. } => {
            for (mode, card) in cards.iter().enumerate() {
                let definition = game.state.cards[*card].definition;
                out.reference(
                    field::MELD_COMPONENT,
                    VisibleReference::definition(Some(definition)),
                );
                out.note(|| {
                    format!(
                        "Order option {} places {} first.",
                        mode + 1,
                        default_content_pack()
                            .definition(definition)
                            .expect("physical card definition")
                            .name
                    )
                });
            }
        }
        Decision::AssignCombatDamage {
            attacker,
            blocker,
            pass,
            minimum,
            remaining,
            last,
            assigned,
            ..
        } => {
            out.object(field::COMBAT_DAMAGE_SOURCE, *attacker);
            if let Some(blocker) = blocker {
                out.object(field::TARGET, *blocker);
            }
            out.field(
                field::ANOTHER_DAMAGE_STEP,
                &matches!(pass, crate::flow::game::CombatDamagePass::FirstStrike),
            );
            if let Some(combat) = &game.state.combat {
                for &id in &combat.first_strikers {
                    if let Some(object) = game.permanent_object(id) {
                        out.object(field::FIRST_STRIKE_PARTICIPANT, object);
                    }
                }
            }
            if blocker.is_some() {
                out.field(field::MINIMUM_ASSIGNMENT, minimum);
                out.field(field::LAST_BLOCKER, last);
            }
            out.field(field::REMAINING, remaining);
            out.field(field::ASSIGNED_COMBAT_DAMAGE, assigned);
        }
        Decision::AllocateRedirection(allocation) => {
            out.object(field::REPLACEMENT_SOURCE, allocation.source);
            match allocation.current().map(|recipient| recipient.target) {
                Some(ProposedDamageTarget::Player(player)) => {
                    out.field(field::DAMAGED_PLAYER, &player)
                }
                Some(ProposedDamageTarget::Object(object)) => {
                    out.object(field::DAMAGE_TARGET, object)
                }
                None => {}
            }
            match allocation.destination {
                ProposedDamageTarget::Player(player) => {
                    out.reference(field::TARGET, VisibleReference::player(player.0))
                }
                ProposedDamageTarget::Object(object) => out.object(field::TARGET, object),
            }
            out.field(field::REMAINING, &(allocation.remaining as i32));
            if !allocation.allocated.is_empty() {
                out.field(field::CHOSEN_SO_FAR, &allocation.allocated);
            }
        }
        Decision::OrderEntryChoices { questions, .. } => {
            for q in questions {
                out.object_id(field::ENTERING_CARD, q.entrant());
            }
        }
        Decision::NameCard {
            after: crate::flow::decision::AfterNaming::Entry { question },
            ..
        } => {
            if let Some(object) = question.object {
                out.object_id(field::ENTERING_CARD, object);
            }
        }
        Decision::ChooseEntryValue {
            question,
            scope,
            bid,
            ..
        } => {
            if let Some(object) = question.object {
                out.object_id(field::ENTERING_CARD, object);
            }
            out.field_with_note(
                field::ENTRY_CHOICE,
                &(&question.kind, scope.start, scope.end),
                || {
                    let kind = question.kind.note();
                    format!("{kind} (options {} to {})", scope.start + 1, scope.end)
                },
            );
            if let Some(bid) = bid {
                out.field(field::LIFE_BID_TOTALS, &bid.totals);
                out.field(field::LIFE_BID_PASSES, &bid.passes);
            }
        }
        Decision::OrderReplacement { candidates, .. } => {
            for (index, candidate) in candidates.iter().enumerate() {
                out.field(field::REPLACEMENT_OPTION, &index);
                out.object(field::REPLACEMENT_SOURCE, candidate.source());
                if let Some(effect) = candidate.effect.declared() {
                    let public = crate::cards::tokens::public_replacement(effect);
                    out.field_tokens(field::REPLACEMENT, public.as_ref());
                } else {
                    out.field_tokens(field::REPLACEMENT, &candidate.effect);
                }
                out.note(|| candidate.description());
            }
        }
        Decision::Scry {
            looked,
            remaining,
            top,
            bottom,
            ..
        } => {
            out.object_ids(field::INSPECTED, looked);
            out.object_ids(field::REMAINING, remaining);
            out.object_ids(field::KEPT_ON_TOP, top);
            out.object_ids(field::PLACED_ON_BOTTOM, bottom);
        }
        Decision::ManifestDread { looked, .. } => out.object_ids(field::INSPECTED, looked),
        Decision::Surveil {
            looked, graveyard, ..
        } => {
            out.object_ids(field::INSPECTED, looked);
            out.object_ids(field::SELECTED_FOR_GRAVEYARD, graveyard);
        }
        Decision::OrderLibrary {
            object_ids,
            next,
            end,
            ..
        } => {
            out.object_ids(field::LIBRARY_ORDER, object_ids);
            out.field(field::ORDERED_PREFIX, next);
            out.field(field::LIBRARY_END, end);
        }
        Decision::ChooseRoomDoor { room, .. } => out.object_ids(field::UNLOCK_DOOR, &[*room]),
        Decision::OrderGraveyard {
            object_ids,
            next,
            rest,
            ..
        } => {
            out.object_ids(field::SELECTED_FOR_GRAVEYARD, object_ids);
            out.field(field::ORDERED_PREFIX, next);
            if let Some((_, ids)) = rest {
                out.object_ids(field::REMAINING, ids);
            }
        }
        Decision::OrderSpellCopies {
            spell,
            exceptions,
            recipients,
            next,
            ..
        } => {
            out.target(field::SPELL_BEING_COPIED, *spell);
            if !exceptions.is_empty() {
                out.field(field::COPY_EXCEPTIONS, exceptions);
            }
            // The acting view renders the committed prefix with the live
            // offer aliases. Keep the existing policy field and reference order.
            out.object_id_fields(field::ORDERED_COPY_RECIPIENTS, &recipients[..*next]);
            out.object_ids(field::REMAINING_COPY_RECIPIENTS, &recipients[*next..]);
        }
        Decision::Payment(progress) | Decision::Behold(progress) => {
            // Only the front component can retain selections made so far.
            // Keep those objects in the visible reference table.
            let mut owed = std::borrow::Cow::Borrowed(progress.owed.as_slice());
            for (index, component) in progress.owed.iter().enumerate() {
                match component {
                    CostComponent::TapPower {
                        power,
                        toward,
                        selected,
                    } if index == 0 && !selected.is_empty() => {
                        out.object_ids(field::CREATURES_CHOSEN_TO_TAP, selected);
                        owed.to_mut()[index] = CostComponent::TapPower {
                            power: *power,
                            toward: *toward,
                            selected: Vec::new(),
                        };
                    }
                    CostComponent::RemoveCounters {
                        from,
                        kind,
                        remaining,
                        choosing_from,
                    } if choosing_from.is_some() => {
                        if index == 0 {
                            if let Some(object) = choosing_from {
                                out.object_id(field::PERMANENT_CHOSEN_FOR_COUNTER_REMOVAL, *object);
                            }
                        }
                        owed.to_mut()[index] = CostComponent::RemoveCounters {
                            from: from.clone(),
                            kind: *kind,
                            remaining: *remaining,
                            choosing_from: None,
                        };
                    }
                    _ => {}
                }
            }
            out.field(field::REMAINING_PAYMENT, &owed);
            out.receipt(&progress.receipt, None, true, || false);
            out.decision_instructions(decision);
            out.once_each_turn(progress.spends);
            if let Some(target) = progress.counters_on_decline {
                out.target(field::COUNTER_ON_DECLINE, target);
            }
        }
        Decision::ChoosePaymentX { .. } | Decision::ChooseOption { .. } => {
            out.decision_instructions(decision);
        }
        Decision::ChooseObject {
            clause,
            excluded,
            optional,
            ..
        } => {
            out.field_with_note(field::CHOICE, &(clause, optional), || {
                let optional = if *optional { " (optional)" } else { "" };
                format!("{}{optional}", clause.note())
            });
            out.decision_instructions(decision);
            for id in excluded {
                out.target(field::EXCLUDED, Target::Permanent(*id));
            }
        }
        Decision::DistributeCounters {
            kind,
            remaining,
            allocations,
            ..
        } => {
            out.summary(|| {
                format!(
                    "{} left to assign.",
                    counted_counters(*kind, *remaining as i64)
                )
            });
            out.field_with_note(field::COUNTERS_REMAINING, &(kind, remaining), || {
                counted_counters(*kind, *remaining as i64)
            });
            for &(object, amount) in allocations {
                let visible = out.visible;
                out.summary(|| {
                    format!(
                        "{} pending on {}.",
                        counted_counters(*kind, i64::from(amount)),
                        Projection::focus_label(visible, object)
                    )
                });
                out.object(field::COUNTER_RECIPIENT, object);
                out.field_with_note(field::SELECTED_SO_FAR, &(kind, amount), || {
                    format!("assigned {}", counted_counters(*kind, i64::from(amount)))
                });
            }
        }
        Decision::SearchNamed {
            owner,
            name,
            remaining,
            any_number,
            hand_exiles,
            ..
        } => {
            let known = name
                .as_deref()
                .and_then(|name| default_content_pack().catalog_name(name));
            let name = name.as_deref().unwrap_or("undefined name");
            out.field_tokens(field::NAMED_SEARCH, &(owner, known, remaining));
            if let Some(exiled) = hand_exiles {
                out.field_with_note(field::EXILED_FROM_HAND, exiled, || {
                    format!("draws {exiled} after the shuffle")
                });
            }
            out.note(|| match remaining {
                Some(limit) => {
                    format!("named search: {name} (seat {}, up to {limit})", owner.0 + 1)
                }
                None if *any_number => {
                    format!("named search: {name} (seat {}, any number)", owner.0 + 1)
                }
                None => format!("named search: {name} (seat {}, all matches)", owner.0 + 1),
            });
        }
        Decision::PartitionPiles {
            player,
            looked,
            next,
            face_up,
            public,
            outcome,
            ..
        } => {
            if *outcome == PileOutcome::SacrificeChosen {
                // Battlefield permanents are public.
                out.object_ids(field::UNASSIGNED_PERMANENTS, &looked[*next..]);
                out.object_ids(field::FIRST_PILE, face_up);
                out.object_ids(
                    field::SECOND_PILE,
                    &pile_members(&looked[..*next], face_up, 1).collect::<Vec<_>>(),
                );
                return Ok(());
            }
            if *public {
                out.object_ids(field::REVEALED_LIBRARY_CARDS, &looked[*next..]);
                out.object_ids(field::FIRST_PILE, face_up);
                out.object_ids(
                    field::SECOND_PILE,
                    &pile_members(&looked[..*next], face_up, 1).collect::<Vec<_>>(),
                );
            } else if visible.shares(*player) {
                out.object_ids(field::INSPECTED, looked);
                out.object_ids(field::FACE_UP_PILE, face_up);
                out.field(field::ORDERED_PREFIX, next);
            }
        }
        Decision::ChoosePile {
            owner,
            looked,
            face_up,
            public,
            outcome,
            ..
        } => {
            let turning = *outcome == PileOutcome::ExileTurnFaceUp;
            if turning && !visible.shares(*owner) {
                return Ok(());
            }
            if *public || turning {
                out.object_ids(field::FIRST_PILE, face_up);
                out.object_ids(
                    field::SECOND_PILE,
                    &pile_members(looked, face_up, 1).collect::<Vec<_>>(),
                );
            } else {
                out.object_ids(field::FACE_UP_PILE, face_up);
                out.field(field::FACE_DOWN_PILE_SIZE, &(looked.len() - face_up.len()));
            }
        }
        Decision::OpponentSplitsRevealed {
            owner,
            revealed,
            chosen,
            remaining,
            ..
        } => {
            out.object_ids(field::REVEALED_CARDS, revealed);
            out.object_ids(field::CHOSEN_REVEALED_CARDS, chosen);
            out.field_with_note(
                field::REVEALED_CHOICES_REMAINING,
                &(owner, remaining),
                || format!("{remaining} by {}", owner.note()),
            );
            out.decision_instructions(decision);
        }
        Decision::DiscardFromRevealedHand {
            owner,
            predicate,
            optional,
            ..
        } => {
            out.field_with_note(field::DISCARD_FROM_HAND, &(owner, predicate), || {
                format!("{} from {}'s hand", predicate.note(), owner.note())
            });
            out.field(field::OPTIONAL, optional);
        }
        Decision::Discard {
            remaining,
            selected,
            ..
        } => {
            out.field(field::DISCARDS_REMAINING, remaining);
            out.object_ids(field::SELECTED_FOR_DISCARD, selected);
        }
        Decision::AttachOnEntry {
            aura, candidates, ..
        } => {
            out.object_id(field::ENTERING_AURA, *aura);
            for &target in candidates {
                out.target(field::LEGAL_ATTACHMENT, target);
            }
        }
        Decision::EachPlayerMay { accepting, .. } => {
            out.field(field::PLAYERS_ACCEPTING, accepting);
            out.decision_instructions(decision);
        }
        Decision::Proliferate {
            candidates, chosen, ..
        } => {
            for &target in candidates {
                out.target(field::CAN_PROLIFERATE, target);
            }
            for &target in chosen {
                out.target(field::CHOSEN_TO_PROLIFERATE, target);
            }
        }
        Decision::LegendRule { groups, keep, .. } => {
            for group in groups {
                out.object_ids(field::LEGEND_GROUP, group);
            }
            out.object_ids(field::LEGENDS_KEPT, keep);
        }
        Decision::EnterAttacking { object, .. } => out.object_id(field::ENTERING_CARD, *object),
        Decision::EnterAsCopy {
            object_id,
            candidates,
            ..
        } => {
            out.object_id(field::ENTERING_CARD, *object_id);
            for target in candidates {
                out.target(field::MAY_COPY, *target);
            }
        }
        Decision::Retarget {
            object,
            chosen,
            may_keep,
            ..
        } => {
            match object {
                crate::flow::retarget::Retargeted::Stack(target) => {
                    out.target(field::RETARGETED_STACK_OBJECT, *target)
                }
                crate::flow::retarget::Retargeted::Copy(copy) => {
                    out.target(field::STACK_OBJECT_BEING_COPIED, copy.original())
                }
            }
            out.field_with_note(field::RETARGET, &(chosen.len(), may_keep), || {
                let keep = if *may_keep { "may" } else { "may not" };
                format!("{} chosen; {keep} keep the old target", chosen.len())
            });
            for target in chosen {
                out.target(field::NEW_TARGET, *target);
            }
            if !chosen.is_empty() {
                out.summary(|| {
                    let labels: Vec<_> = chosen
                        .iter()
                        .map(|target| Projection::label(visible.target(*target).reference))
                        .collect();
                    format!("New targets chosen so far: {}.", labels.join(", "))
                });
            }
            if let Some(target) = game.inherited_target(object, chosen.len()) {
                out.target(field::INHERITED_TARGET, target);
            }
        }
        Decision::ExileLinked {
            owner,
            zone,
            predicate,
            up_to,
            until,
            terms,
            grantee,
            source,
            ..
        } => {
            out.field_with_note(
                field::LINKED_EXILE,
                &(owner, zone, predicate, up_to, until, terms, grantee),
                || {
                    let limit = if *up_to { "up to " } else { "" };
                    format!(
                        "{limit}{} from {}'s {}; {} may play them {} ({})",
                        predicate.note(),
                        owner.note(),
                        zone.note(),
                        grantee.note(),
                        until.note(),
                        terms.note()
                    )
                },
            );
            if let Some(source) = source {
                out.object(field::LINKED_SOURCE, *source);
            }
        }
        Decision::CastDuringResolution { offer, spends, .. } => {
            use crate::{
                flow::decision::{Leftover, OfferedCards},
                state::zone::ZoneType,
            };
            out.field(
                field::PAY_CASTING_COSTS,
                &(offer.cost != PlayCost::WithoutPayingManaCost),
            );
            match &offer.cards {
                OfferedCards::Zone(ZoneType::Graveyard) => {
                    out.field(field::CAST_FROM_GRAVEYARD, &offer.predicate)
                }
                OfferedCards::Zone(_) => out.field(field::CAST_FROM_HAND, &offer.predicate),
                OfferedCards::Objects(objects) => {
                    for (object, zone) in game.live_cast_objects(objects) {
                        let field = if zone == ZoneType::Exile {
                            field::CAST_FROM_EXILE
                        } else {
                            field::CAST_FROM_GRAVEYARD
                        };
                        out.object_id(field, object);
                    }
                }
                OfferedCards::Library(objects) => {
                    for object in objects {
                        out.object_id(field::CAST_FROM_LIBRARY, *object);
                    }
                }
                OfferedCards::ExiledWith { source, owner } => {
                    out.object(field::EXILED_WITH, source.creator);
                    out.field(field::CAST_PREDICATE, &offer.predicate);
                    if !owner.is_any() {
                        out.field(field::CAST_OWNER, owner);
                    }
                }
            }
            if offer.leave_stack == crate::state::permission::LeaveStack::ExileInsteadOfGraveyard {
                out.field(field::EXILE_INSTANTS_AND_SORCERIES, &true);
            }
            if offer.leave_stack
                == crate::state::permission::LeaveStack::BottomOfLibraryInsteadOfGraveyard
            {
                out.field(field::BOTTOM_OF_LIBRARY_INSTEAD_OF_GRAVEYARD, &true);
            }
            for limit in [offer.below, offer.budget].into_iter().flatten() {
                out.field(field::SPELL_MANA_VALUE_LIMIT, &limit);
            }
            out.decision_instructions(decision);
            if let Leftover::Bottom(exiled) = &offer.leftover {
                for exiled in exiled {
                    out.object_id(field::CASCADE_EXILED, *exiled);
                }
            }
            out.once_each_turn(*spends);
        }
        Decision::ManaUpfront { activation, .. } => {
            if let Some(x) = activation.announced_x {
                out.field(field::X, &x);
            }
            out.receipt(&activation.chosen, None, true, || false);
        }
        Decision::ManaChoice {
            production: crate::flow::decision::ManaProduction::Split { split, .. },
            ..
        } => {
            out.field_with_note(
                field::CHOSEN_SO_FAR,
                &(split.selected, split.remaining),
                || split.progress(),
            );
        }
        // Output and caller chains already have relation frames. Naming has name candidates.
        Decision::ManaChoice { .. } | Decision::Learn { .. } | Decision::NameCard { .. } => {}
    }
    Ok(())
}

/// "create 2 tapped Rat tokens attacking with a +1/+1 counter on each": the
/// resolved count and the entry terms replacements settled (CR 111.2, 508.4,
/// 614.1c), so the sentence matches what will enter.
fn pending_tokens_description(
    count: i32,
    noun: &str,
    entry: &ZoneEntry,
    attacking: bool,
) -> String {
    let plural = count != 1;
    let mut text = format!(
        "create {count} {}{noun}{}",
        if entry.tapped { "tapped " } else { "" },
        if plural { "s" } else { "" },
    );
    if attacking {
        text.push_str(" attacking");
    }
    let counters: Vec<String> = entry
        .counters
        .iter()
        .map(|(kind, amount)| {
            let name = counter_description(kind);
            if amount == 1 {
                let article = if name.starts_with(['a', 'e', 'i', 'o', 'u']) {
                    "an"
                } else {
                    "a"
                };
                format!("{article} {name} counter")
            } else {
                format!("{amount} {name} counters")
            }
        })
        .collect();
    if !counters.is_empty() {
        let each = if plural { "each" } else { "it" };
        text.push_str(&format!(" with {} on {each}", counters.join(" and ")));
    }
    text
}

/// Text, policy word and player for the events retained by complete_with_event.
pub(crate) fn completion_terms(
    event: &GameEvent,
) -> Result<(&'static str, &'static str, PlayerId), AgentError> {
    Ok(match *event {
        GameEvent::Explored { controller, .. } => ("explore", "GameEvent::Explored", controller),
        GameEvent::Scried { player, .. } => ("scry", "GameEvent::Scried", player),
        GameEvent::Proliferated { player } => ("proliferate", "GameEvent::Proliferated", player),
        GameEvent::Surveilled { player } => ("surveil", "GameEvent::Surveilled", player),
        GameEvent::ManifestedDread { player, .. } => {
            ("manifest dread", "GameEvent::ManifestedDread", player)
        }
        GameEvent::Connived { player } => ("connive", "GameEvent::Connived", player),
        GameEvent::Discovered { player, .. } => ("discover", "GameEvent::Discovered", player),
        GameEvent::Investigated { player } => ("investigate", "GameEvent::Investigated", player),
        GameEvent::LibrarySearched { player } => {
            ("library search", "GameEvent::LibrarySearched", player)
        }
        GameEvent::GaveGift { player } => ("gift", "GameEvent::GaveGift", player),
        _ => {
            return Err(AgentError(format!(
                "unsupported operation completion {:?}",
                event.kind()
            )))
        }
    })
}

#[cfg(test)]
mod tests {
    use crate::flow::decision::Frame;
    use crate::state::ability::DamageKind;
    use crate::state::ability::DamageRecipientFilter;
    use crate::state::ability::Per;
    use crate::state::ability::TriggerSubject;
    use crate::state::stack_object::TriggerOccurrence;
    use std::collections::BTreeMap;

    use super::*;
    use crate::{
        agent::{
            ability_description::triggered_ability_description,
            record_vocabulary::missing_program_tokens,
        },
        cards::{
            content_pack::DefinitionKind,
            tokens::{name_value, TokenKind},
        },
        flow::{decision::SuspendedResolution, zones::TransformCause},
        state::{
            ability::{Aggregate, ObjectProperty, ObjectSelector, TriggeredAbility},
            effect::EffectDuration,
            game_object::{Object, ObjectKind, PlayerId, PublicId},
            permanent::CounterKind,
            player::PlayerConfig,
            predicate::CardPredicate,
            zone::ZoneType,
        },
    };

    fn mountain_game(seed: u64) -> Game {
        mountain_game_with(seed, &[])
    }

    fn mountain_game_with(seed: u64, cards: &[&str]) -> Game {
        let mut deck = BTreeMap::from([("Mountain".to_string(), 40 - 4 * cards.len())]);
        deck.extend(cards.iter().map(|&name| (name.to_string(), 4)));
        Game::new(
            vec![
                PlayerConfig::new("p0", deck.clone()),
                PlayerConfig::new("p1", deck),
            ],
            seed,
            false,
        )
    }

    fn entry_notes(game: &Game, face: EntryFace) -> Vec<String> {
        let visible = game.view_for_seat(PlayerId(0));
        let mut out = Projection::new(&visible, true);
        out.entry(&ZoneEntry {
            face,
            ..Default::default()
        });
        out.text.expect("text projection").notes
    }

    fn token_copy_batch(
        game: &Game,
        source: &crate::state::game_object::Object,
        exceptions: Vec<CopyException>,
    ) -> EventBatch {
        game.event_batch(
            EventBinding::None,
            [ProposedEvent::CreateTokens {
                definition: Box::new(TokenSource::Copy {
                    values: default_content_pack().copiable_values(source),
                    exceptions,
                }),
                controller: source.owner,
                count: 1,
                added: None,
                entry: ZoneEntry::default(),
            }],
        )
    }

    fn projected_frame(
        game: &Game,
        write: impl FnOnce(&mut Projection<'_, '_>),
    ) -> ContinuationFrame {
        let visible = game.view_for_seat(PlayerId(0));
        let mut out = Projection::new(&visible, false);
        write(&mut out);
        let mut frame = ContinuationFrame::default();
        out.finish(&mut frame);
        frame
    }

    fn label(name: &str) -> (u16, i32) {
        (TokenKind::Text as u16, name_value(name))
    }

    #[test]
    fn choose_object_note_is_card_text() {
        let game = mountain_game(11);
        let visible = game.view_for_seat(PlayerId(0));
        let mut out = Projection::new(&visible, true);
        project_decision(
            &mut out,
            &Decision::ChooseObject {
                player: PlayerId(0),
                clause: crate::state::ability::ObjectClause::creature_you_control(),
                excluded: Vec::new(),
                optional: true,
                effect: Box::new(Effect::GainLife {
                    who: crate::state::ability::PlayerSelector::You,
                    amount: EffectValue::Fixed(1),
                }),
            },
        )
        .unwrap();
        let notes = out.text.unwrap().notes;
        assert!(
            notes.contains(&"choice: Choose a creature you control (optional)".to_owned()),
            "{notes:?}"
        );
    }

    /// Different costs must not read alike: the note keeps every payload.
    #[test]
    fn cost_notes_keep_predicates_and_counter_kinds() {
        let remove = |kind| CostComponent::RemoveCounters {
            from: ObjectSelector::This,
            kind: Some(kind),
            remaining: 2,
            choosing_from: None,
        };
        let notes = [
            CostComponent::Discard,
            CostComponent::DiscardMatching(Box::new(CardPredicate::subtype("Mountain"))),
            remove(CounterKind::Charge),
            remove(CounterKind::PlusOnePlusOne),
        ]
        .map(|cost| cost.note());
        assert_ne!(notes[0], notes[1]);
        assert!(notes[1].contains("Mountain"), "{}", notes[1]);
        assert!(
            notes[2].starts_with("remove 2 charge counters"),
            "{}",
            notes[2]
        );
        assert!(
            notes[3].starts_with("remove 2 +1/+1 counters"),
            "{}",
            notes[3]
        );
    }

    #[test]
    fn departed_permanent_with_granted_trigger_reads_as_text() {
        use crate::state::ability::{AbilityOrigin, EffectiveTrigger};

        let mut game = mountain_game(12);
        let id = game
            .scenario_force_battlefield(PlayerId(0), "Mountain", false)
            .unwrap();
        let object = game.permanent_object(id).unwrap();
        game.move_object(object, ZoneType::Graveyard);
        let mut lki = game.object_lki(object).unwrap().clone();
        let ability = default_content_pack()
            .definitions()
            .find_map(|card| card.printed.abilities.first().cloned())
            .expect("a card with a triggered ability");
        let expected = triggered_ability_description(&ability, "permanent");
        lki.granted_abilities = Box::new([EffectiveTrigger {
            origin: AbilityOrigin::Own,
            inherited_from: None,
            acquired: None,
            slot: 3,
            ability,
            program: false,
        }]);

        let note = lki_characteristics_description(&lki);
        assert!(note.contains(&expected), "{note}");
        for internal in ["EffectiveTrigger", "origin", "slot", "::"] {
            assert!(!note.contains(internal), "{internal} in {note}");
        }
    }

    #[test]
    fn cycling_completion_has_catalog_tokens() {
        use crate::state::stack_object::ActivatedAbilityOnStack;

        let game = mountain_game(7);
        let player = PlayerId(0);
        let source_object = game.state.zones.zone_objects(ZoneType::Hand, player)[0];
        let frame = projected_frame(&game, |out| {
            out.completion(&RootCompletion::Activated {
                ability: ActivatedAbilityOnStack {
                    bound: Default::default(),
                    copiable_ability: None,
                    program: false,
                    cant_be_copied: false,
                    source_transforms: 0,
                    inherited_from: None,
                    id: PublicId(0),
                    controller: player,
                    source_definition_id: game.state[source_object].definition_id,
                    source_object,
                    ability_index: 0,
                    answers: Default::default(),
                    attached: None,
                    x: 0,
                    loyalty_change: None,
                    linked_set: None,
                    acquired: None,
                    paid: PaymentReceipt::default(),
                },
                source_after_cost: None,
                cycling: true,
                exhaust: false,
            })
            .unwrap();
        });
        assert!(frame.effect_execution.contains(&label("cycling")));
    }

    #[test]
    fn reserved_counter_removals_report_commitment_without_a_zone_change() {
        let mut game = mountain_game(7);
        let player = PlayerId(0);
        let object = game.state.zones.zone_objects(ZoneType::Hand, player)[0];
        let object = game.move_object(object, ZoneType::Battlefield);
        let mut receipt = PaymentReceipt::default();
        receipt.contribute(
            object,
            How::CounterRemoved(CounterKind::Charge),
            Toward::Printed,
        );
        let visible = game.view_for_seat(player);
        for (pending, expected) in [
            (
                true,
                "Mountain, charge counter removed when the payment completes",
            ),
            (false, "removed a charge counter from Mountain"),
        ] {
            let mut out = Projection::new(&visible, true);
            out.receipt(&receipt, Some(object), pending, || false);
            assert_eq!(
                out.text.unwrap().summary,
                [format!("Paid with: {expected}.")]
            );
        }
    }

    #[test]
    fn graveyard_exile_contributions_report_pending_and_committed_text() {
        for (toward, suffix) in [
            (Toward::Delve, " to delve"),
            (Toward::Forage, " to forage"),
            (Toward::GraveyardExile, " from your graveyard"),
            (Toward::LinkedGraveyardExile, " from your graveyard"),
        ] {
            let mut game = mountain_game(7);
            let player = PlayerId(0);
            let object = game.state.zones.zone_objects(ZoneType::Hand, player)[0];
            let graveyard_id = game.move_object(object, ZoneType::Graveyard);
            let mut receipt = PaymentReceipt::default();
            receipt.contribute(graveyard_id, How::Exiled, toward);

            let pending = {
                let visible = game.view_for_seat(player);
                let mut out = Projection::new(&visible, true);
                out.receipt(&receipt, None, true, || false);
                out.text.unwrap().summary
            };
            assert_eq!(
                pending,
                [format!("Paid with: Mountain, chosen for exile{suffix}.")],
                "{toward:?}"
            );

            // Commit the exile; the receipt keeps the graveyard ObjectId and
            // contribution_phrase resolves the exiled appearance (CR 400.7j).
            let _exiled = game.move_object(graveyard_id, ZoneType::Exile);
            let committed = {
                let visible = game.view_for_seat(player);
                let mut out = Projection::new(&visible, true);
                out.receipt(&receipt, None, false, || false);
                out.text.unwrap().summary
            };
            assert_eq!(
                committed,
                [format!("Paid with: exiled Mountain{suffix}.")],
                "{toward:?}"
            );
        }
    }

    #[test]
    fn resolution_payment_projects_selected_objects_as_joins() {
        use crate::flow::payment::PaymentProgress;

        let mut game = mountain_game(7);
        let player = PlayerId(0);
        let object = game.state.zones.zone_objects(ZoneType::Hand, player)[0];
        let object = game.move_object(object, ZoneType::Battlefield);
        let cases = [
            (
                "creatures chosen to tap",
                CostComponent::TapPower {
                    power: 4,
                    toward: Toward::Crew,
                    selected: vec![object],
                },
                CostComponent::TapPower {
                    power: 4,
                    toward: Toward::Crew,
                    selected: Vec::new(),
                },
            ),
            (
                "permanent chosen for counter removal",
                CostComponent::RemoveCounters {
                    from: ObjectSelector::This,
                    kind: None,
                    remaining: 2,
                    choosing_from: Some(object),
                },
                CostComponent::RemoveCounters {
                    from: ObjectSelector::This,
                    kind: None,
                    remaining: 2,
                    choosing_from: None,
                },
            ),
        ];
        for (reference, selected, public) in cases {
            let decision = Decision::Payment(PaymentProgress::new(
                player,
                vec![selected],
                Vec::new(),
                Vec::new(),
            ));
            let frame = projected_frame(&game, |out| project_decision(out, &decision).unwrap());
            let tokens = &frame.effect_execution;
            let index = tokens
                .iter()
                .position(|&token| token == label("remaining payment"))
                .unwrap();
            let expected =
                crate::cards::tokens::rules_tokens(&[public], default_content_pack()).unwrap();
            assert_eq!(&tokens[index + 1..][..expected.len()], expected.as_slice());
            let index = tokens
                .iter()
                .rposition(|&token| token == label(reference))
                .unwrap();
            let slot = tokens[index + 1].1 as usize;
            let visible = game.view_for_seat(player).object_reference(object);
            assert!(visible.object.is_some());
            assert_eq!(frame.effect_execution_references[slot - 1], visible);
        }
    }

    fn referenced_definition(frame: &ContinuationFrame, name: &str) -> Option<u32> {
        let tokens = &frame.effect_execution;
        let offset = tokens.iter().position(|&token| token == label(name))?;
        let slot = tokens[offset + 1].1 as usize;
        frame.effect_execution_references[slot - 1].definition
    }

    fn assert_pending_exceptions(frame: &ContinuationFrame, expected: &[CopyException]) {
        let tokens = &frame.effect_execution;
        let start = tokens
            .iter()
            .position(|&t| t == label("copy exceptions"))
            .unwrap()
            + 1;
        let end = tokens
            .iter()
            .position(|&t| t == label("bind result"))
            .unwrap();
        assert_eq!(
            tokens[start..end],
            crate::cards::tokens::rules_tokens(&expected, default_content_pack()).unwrap()
        );
    }

    fn departing_copy_frame(game: &mut Game, object: ObjectId) -> ContinuationFrame {
        game.move_object(object, ZoneType::Graveyard);
        let lki = game.object_lki(object).expect("departed permanent");
        assert!(lki.copiable.is_some());
        projected_frame(game, |out| out.lki(lki, CharacteristicSource::Fresh))
    }

    fn become_copy(
        game: &mut Game,
        source: ObjectId,
        target: ObjectId,
        duration: Option<EffectDuration>,
    ) {
        let mut frame = Frame::new(
            PlayerId(0),
            vec![Effect::BecomeCopy {
                what: ObjectSelector::This,
                of: ObjectSelector::Selected,
                exceptions: vec![],
                retain_ability: false,
                duration,
            }],
        );
        frame.bind_source(Some(source), Some(source));
        frame.scope_mut().selected.push(target);
        game.run_execution(frame).unwrap();
    }

    fn create_copy(game: &mut Game, source: ObjectId) {
        let mut frame = Frame::new(
            PlayerId(0),
            vec![Effect::CreateTokenCopy {
                count: 1.into(),
                of: ObjectSelector::This,
                exceptions: vec![],
                tapped: false,
                tapped_and_attacking: false,
            }],
        );
        frame.bind_source(Some(source), Some(source));
        game.run_execution(frame).unwrap();
    }

    fn only_token(game: &Game) -> ObjectId {
        let mut tokens = game
            .state
            .latest_objects()
            .filter(|(_, card)| card.kind() == ObjectKind::Token);
        let (token, _) = tokens.next().unwrap();
        assert!(tokens.next().is_none());
        token
    }

    #[test]
    fn double_faced_copy_rows_use_the_shown_catalog_face() {
        let pack = default_content_pack();
        let player = PlayerId(0);
        let cards = [
            "Mirrorhall Mimic",
            "Glasspool Mimic",
            "Delver of Secrets",
            "Stitched Assistant",
            "Cecil, Dark Knight",
        ];
        let [mirrorhall, glasspool, delver, assistant, cecil] = cards;
        let mut game = mountain_game_with(554, &cards);
        game.keep_opening_hands();
        let assistant = game
            .scenario_force_battlefield(player, assistant, true)
            .unwrap();
        let zombie = game.create_token("token.zombie", player).unwrap();
        let front = game
            .scenario_force_battlefield(player, cecil, true)
            .unwrap();
        let back = game
            .scenario_force_battlefield(player, cecil, true)
            .unwrap();
        game.transform_permanent(back, TransformCause::Instruction);
        let [assistant, zombie, front, back] =
            [assistant, zombie, front, back].map(|id| game.permanent_object(id).unwrap());
        let top = game.state.zones.top(ZoneType::Library, player).unwrap();
        let manifest = game.manifest(top, player);

        let cecil = &game.state[front];
        let token = Object::token_with_copiable_values(
            PublicId(0),
            player,
            &pack.copiable_values(cecil),
            &[],
        );
        for control in [cecil, &token] {
            let values = pack.copiable_values(control);
            assert_eq!(values.definition.back_face, None);
            assert_eq!(
                values.exposed_back_face(),
                Some(game.state[back].definition_id)
            );
        }

        let mut modified = pack.copiable_values(cecil);
        std::sync::Arc::make_mut(&mut modified.definition.printed).name = "Modified Cecil".into();
        let frame = projected_frame(&game, |out| out.copiable_values(&modified, &[], None));
        assert!(frame.effect_execution.windows(2).any(|pair| pair
            == [
                (TokenKind::Field as u16, name_value("back_face")),
                (
                    TokenKind::DefinitionRef as u16,
                    game.state[back].definition_id.0 as i32
                )
            ]));
        assert_eq!(
            missing_program_tokens(&frame.effect_execution),
            Default::default()
        );

        for (target, catalog) in [
            (assistant, Some(game.state[assistant].definition_id)),
            (zombie, Some(game.state[zombie].definition_id)),
            (manifest, None),
            (front, Some(cecil.definition_id)),
            (back, Some(game.state[back].definition_id)),
        ] {
            for (host, duration) in [
                (mirrorhall, None),
                (glasspool, None),
                (delver, Some(EffectDuration::EndOfTurn)),
            ] {
                let mut game = game.clone();
                let permanent = game.scenario_force_battlefield(player, host, true).unwrap();
                let object = game.permanent_object(permanent).unwrap();
                become_copy(&mut game, object, target, duration);

                let case = format!("{host} copying {:?}", game.state[target].name);
                let values = if duration.is_some() {
                    game.state.effects.copy_on(object).unwrap().0
                } else {
                    &pack.copiable_values(&game.state[object])
                };
                assert!(values.copy_overrides_faces, "{case}");
                let faces = values.faces.as_ref().unwrap();
                assert_eq!(faces.front, faces.back, "{case}");
                assert_eq!(faces.front.0, game.state[target].definition_id, "{case}");
                assert_eq!(faces.front.1, values.definition.printed, "{case}");
                let mut copy = Object::token_with_copiable_values(PublicId(0), player, values, &[]);
                copy.show_transforming_face(faces.turned_over());
                let turned = token_copy_batch(&game, &copy, vec![]);
                let turned = projected_frame(&game, |out| out.batch(&turned));
                assert!(turned.effect_execution.contains(&label("copy front face")));
                assert_eq!(
                    referenced_definition(&turned, "copy front face"),
                    game.state[target].definition_id.catalog_id().map(|id| id.0),
                    "{case}"
                );
                assert_eq!(values.definition.back_face, None, "{case}");
                assert_eq!(pack.catalog_copiable_row(values), catalog, "{case}");

                let batch = token_copy_batch(&game, &game.copiable_object(object), vec![]);
                let pending = projected_frame(&game, |out| out.batch(&batch));
                if target == front {
                    assert!(!pending
                        .effect_execution
                        .contains(&(TokenKind::Structure as u16, name_value("CardDefinition"))));
                }
                let departed = departing_copy_frame(&mut game, object);
                assert!(!pending.effect_execution.contains(&label("copy front face")));
                for frame in [pending, turned, departed] {
                    let tokens = &frame.effect_execution;
                    assert!(tokens.contains(&label("copy overrides faces")), "{case}");
                    assert_eq!(missing_program_tokens(tokens), Default::default(), "{case}");
                }
            }
        }
    }

    /// CR 707.2b, 707.8a. Cleanup ends the effect on Delver alone.
    #[test]
    fn token_copy_keeps_both_faces_after_the_source_copy_expires() {
        let player = PlayerId(0);
        let mut game = mountain_game_with(7072, &["Delver of Secrets", "Stitched Assistant"]);
        game.keep_opening_hands();
        let delver = game
            .scenario_force_battlefield(player, "Delver of Secrets", true)
            .unwrap();
        let donor = game
            .scenario_force_battlefield(player, "Stitched Assistant", true)
            .unwrap();
        let object = game.permanent_object(delver).unwrap();
        let target = game.permanent_object(donor).unwrap();
        become_copy(&mut game, object, target, Some(EffectDuration::EndOfTurn));
        create_copy(&mut game, object);
        assert_eq!(game.characteristics(delver).name, "Stitched Assistant");
        game.end_turn_effects();
        assert_eq!(game.characteristics(delver).name, "Delver of Secrets");
        let token = only_token(&game);
        let permanent = game.state.permanent_of(token).unwrap();
        game.transform_permanent(permanent, TransformCause::Instruction);
        assert!(game.state[token].is_transformed());
        assert_eq!(game.characteristics(permanent).name, "Stitched Assistant");
    }

    #[test]
    fn pending_token_copy_of_an_overridden_manifest_admits_both_viewers() {
        use crate::state::{
            ability::Actor,
            card::ReplacementEffect,
            player::{DecklistMode, GameSetup},
        };
        let player = PlayerId(0);
        let pack = default_content_pack();
        // The viewer knows their own deck even with closed lists. Put the Mimic
        // in the opponent's deck and return it there before capture.
        let mut setup = GameSetup::from(vec![
            PlayerConfig::new("p0", BTreeMap::from([("Mountain".into(), 40)])),
            PlayerConfig::new(
                "p1",
                BTreeMap::from([("Mountain".into(), 39), ("Mirrorhall Mimic".into(), 1)]),
            ),
        ]);
        setup.decklists = DecklistMode::Closed;
        let mut game = Game::new(setup, 7078, false);
        game.keep_opening_hands();
        let mimic = game
            .scenario_force_battlefield(PlayerId(1), "Mirrorhall Mimic", true)
            .unwrap();
        let top = game.state.zones.top(ZoneType::Library, player).unwrap();
        let manifest = game.manifest(top, player);
        let object = game.permanent_object(mimic).unwrap();
        let faces = pack.transforming_faces(&game.state[object]).unwrap();
        let hidden = [faces.front.0, faces.back.0];
        become_copy(&mut game, object, manifest, None);
        create_copy(&mut game, object);
        game.move_object(object, ZoneType::Library);
        let token = only_token(&game);
        let permanent = game.state.permanent_of(token).unwrap();
        for multiplier in [2, 3] {
            let land = game
                .scenario_force_battlefield(player, "Mountain", true)
                .unwrap();
            let id = game.permanent_object(land).unwrap();
            game.state[id].replacement_effects = vec![ReplacementEffect::MultiplyTokens {
                controlled_by: Actor::You,
                predicate: CardPredicate::default(),
                multiplier,
            }];
        }
        for back_up in [false, true] {
            let mut branch = game.clone();
            if back_up {
                branch.transform_permanent(permanent, TransformCause::Instruction);
            }
            assert_eq!(branch.state[token].is_transformed(), back_up);
            create_copy(&mut branch, token);
            branch.publish_action_space(branch.suspended_decision_action_space().unwrap());
            for viewer in [player, PlayerId(1)] {
                crate::policy_input::project_for_player(&branch, viewer, usize::MAX, false)
                    .unwrap()
                    .admit()
                    .unwrap();
            }
            let capture = branch.capture_decision(player, 0).unwrap();
            for id in hidden {
                assert!(!capture.definitions.contains_key(&id.0));
            }
        }
    }

    #[test]
    fn last_known_characteristics_match_a_fresh_projection_in_both_forks() {
        let mut game = mountain_game(554);
        let owner = PlayerId(0);
        let source = default_content_pack()
            .instantiate("Gray Ogre", owner, PublicId(0))
            .unwrap();
        let batch = token_copy_batch(
            &game,
            &source,
            vec![CopyException::SetBasePt {
                power: Some(7),
                toughness: None,
            }],
        );
        let token = game.complete_immediate_batch(batch).unwrap()[0]
            .arrivals()
            .next()
            .unwrap();
        game.move_object(token, ZoneType::Exile);
        let departure = RetainedDeparture::new(token);
        let check = |game: &Game, viewer| {
            let visible = game.view_for_seat(viewer);
            let project = |cache| {
                let mut out = Projection::new(&visible, true);
                out.lki(game.object_lki(token).unwrap(), cache);
                let mut frame = ContinuationFrame::default();
                out.finish(&mut frame);
                frame
            };
            let fresh = project(CharacteristicSource::Fresh);
            assert_eq!(project(CharacteristicSource::Move(&departure)), fresh);
            let target = Target::Permanent(game.object_lki(token).unwrap().permanent);
            let mut out = Projection::new(&visible, true);
            out.retained_target(target, None);
            out.retained_target(target, None);
            let mut frame = ContinuationFrame::default();
            out.finish(&mut frame);
            assert_eq!(frame, fresh);
            fresh.effect_execution
        };
        let before = check(&game, owner);
        let mut fork = game.clone();
        let mut lki = fork.object_lki(token).unwrap().clone();
        lki.counters.change(CounterKind::PlusOnePlusOne, 3);
        fork.record_object_lki(lki);
        for viewer in [owner, PlayerId(1)] {
            assert_ne!(check(&fork, viewer), before);
            assert_eq!(check(&game, viewer), before);
        }
    }

    #[test]
    fn last_known_token_copy_reuses_the_departed_reference_and_keeps_exceptions() {
        let pack = default_content_pack();
        let viewer = PlayerId(0);
        let mut game = mountain_game(554);
        let source = pack.instantiate("Gray Ogre", viewer, PublicId(0)).unwrap();
        for excepted in [false, true] {
            let exceptions = if excepted {
                vec![CopyException::SetBasePt {
                    power: Some(4),
                    toughness: Some(5),
                }]
            } else {
                Vec::new()
            };
            let batch = token_copy_batch(&game, &source, exceptions);
            let results = game.complete_immediate_batch(batch).unwrap();
            let token = results[0].arrivals().next().unwrap();
            let frame = departing_copy_frame(&mut game, token);
            let tokens = &frame.effect_execution;
            assert_eq!(
                frame.effect_execution_references[0].definition,
                Some(source.definition_id.0)
            );
            assert!(!tokens.contains(&label("copy definition")));
            assert!(!tokens.contains(&(TokenKind::Structure as u16, name_value("CardDefinition"))));
            assert_eq!(tokens.contains(&label("copy exceptions")), excepted);
            assert_eq!(
                tokens.contains(&(
                    TokenKind::Variant as u16,
                    name_value("Modification::SetBasePt")
                )),
                excepted
            );
            assert_eq!(
                tokens
                    .iter()
                    .filter(
                        |&&token| token == (TokenKind::Structure as u16, name_value("CardDefId"))
                    )
                    .count(),
                1,
                "only the existing last known definition field carries a raw id"
            );
        }
    }

    #[test]
    fn last_known_copiable_forms_without_catalog_faces_keep_the_full_definition() {
        let pack = default_content_pack();
        let viewer = PlayerId(0);
        let mut game = mountain_game(554);
        let face_down = game.state.zones.top(ZoneType::Library, viewer).unwrap();
        let face_down = game.manifest(face_down, viewer);
        let full_definition = (TokenKind::Structure as u16, name_value("CardDefinition"));
        let frame = departing_copy_frame(&mut game, face_down);
        assert!(frame.effect_execution.contains(&full_definition));
        assert!(frame.effect_execution_references[0].definition.is_none());

        let mut cecil = pack
            .instantiate("Cecil, Dark Knight", viewer, PublicId(0))
            .unwrap();
        let front = pack.transforming_faces(&cecil).unwrap();
        for faces in [front.clone(), front.turned_over()] {
            cecil.show_transforming_face(faces);
            let permanent = game
                .scenario_force_battlefield(viewer, "Mountain", true)
                .unwrap();
            let object = game.permanent_object(permanent).unwrap();
            game.state[object].become_copy_of(&cecil, &[]);
            let frame = departing_copy_frame(&mut game, object);
            assert!(
                frame.effect_execution.contains(&full_definition),
                "{} is single-faced",
                cecil.name
            );
        }
    }

    #[test]
    fn fallback_copy_encodes_only_exceptions_still_to_apply() {
        use crate::state::ability::{TriggerCondition, TriggerSubject};

        let pack = default_content_pack();
        let viewer = PlayerId(0);
        let mut game = mountain_game(554);
        let cecil = pack
            .instantiate("Cecil, Dark Knight", viewer, PublicId(0))
            .unwrap();
        let inherited = CopyException::GrantTriggered(Box::new(TriggeredAbility {
            condition: TriggerCondition::dies(TriggerSubject::This),
            intervening_if: None,
            program: vec![Effect::gain_life(2)].into(),
        }));
        let permanent = game
            .scenario_force_battlefield(viewer, "Mountain", true)
            .unwrap();
        let object = game.permanent_object(permanent).unwrap();
        game.state[object].become_copy_of(&cecil, &[inherited]);

        let extra = CopyException::Nonlegendary;
        let batch = token_copy_batch(&game, &game.state[object], vec![extra.clone()]);
        let pending = projected_frame(&game, |out| out.batch(&batch));
        let departed = departing_copy_frame(&mut game, object);

        for frame in [&departed, &pending] {
            let tokens = &frame.effect_execution;
            assert!(tokens.contains(&(TokenKind::Structure as u16, name_value("CardDefinition"))));
            assert_eq!(
                tokens
                    .iter()
                    .filter(|&&token| {
                        token == (TokenKind::Variant as u16, name_value("Effect::GainLife"))
                    })
                    .count(),
                1,
                "the full definition includes the granted ability once"
            );
        }
        assert!(!departed
            .effect_execution
            .contains(&label("copy exceptions")));
        assert_pending_exceptions(&pending, &[extra]);
    }

    #[test]
    fn pending_token_copy_of_a_melded_permanent_references_the_catalog() {
        let pack = default_content_pack();
        let viewer = PlayerId(0);
        let game = mountain_game(554);
        let result = pack.definition_id("Ragnarok, Divine Deliverance").unwrap();
        assert_eq!(pack.row(result).unwrap().kind, DefinitionKind::MeldResult);
        let mut fang = pack
            .instantiate("Fang, Fearless l'Cie", viewer, PublicId(0))
            .unwrap();
        fang.show_melded(result, pack.definition(result).unwrap().printed.clone());
        let batch = token_copy_batch(&game, &fang, Vec::new());
        let frame = projected_frame(&game, |out| out.batch(&batch));
        let tokens = &frame.effect_execution;
        assert_eq!(
            referenced_definition(&frame, "copy definition"),
            Some(result.0)
        );
        assert!(!tokens.contains(&(TokenKind::Structure as u16, name_value("CardDefinition"))));
    }

    #[test]
    fn pending_token_copy_keeps_catalog_faces_and_applies_new_exceptions_after_inherited_ones() {
        let pack = default_content_pack();
        let viewer = PlayerId(0);
        let game = mountain_game(554);
        let ran = pack
            .instantiate("Ran and Shaw", viewer, PublicId(0))
            .unwrap();
        let mut cecil = pack
            .instantiate("Cecil, Dark Knight", viewer, PublicId(0))
            .unwrap();
        let cecil_front = cecil.definition_id;
        let inherited = CopyException::SetBasePt {
            power: Some(7),
            toughness: None,
        };
        let back = pack.transforming_faces(&cecil).unwrap().turned_over();
        cecil.apply_copy_exceptions(std::slice::from_ref(&inherited));
        cecil.show_transforming_face(back);
        let extra = CopyException::Nonlegendary;
        for (source, front, expected) in [
            (&ran, None, vec![extra.clone()]),
            (&cecil, Some(cecil_front), vec![inherited, extra.clone()]),
        ] {
            let batch = token_copy_batch(&game, source, vec![extra.clone()]);
            let frame = projected_frame(&game, |out| out.batch(&batch));
            let tokens = &frame.effect_execution;
            assert_eq!(
                referenced_definition(&frame, "copy definition"),
                Some(source.definition_id.0)
            );
            assert_eq!(
                referenced_definition(&frame, "copy front face"),
                front.map(|id| id.0)
            );
            for name in ["CardDefinition", "CardDefId", "CopyEffect"] {
                assert!(!tokens.contains(&(TokenKind::Structure as u16, name_value(name))));
            }
            assert_pending_exceptions(&frame, &expected);
        }
    }

    #[test]
    fn last_known_cast_caller_and_announcement_each_describe_departed_objects() {
        use crate::state::mana::ManaCost;

        let viewer = PlayerId(0);
        let mut game = mountain_game_with(554, &["Lightning Bolt"]);
        game.keep_opening_hands();
        let departed = std::array::from_fn::<_, 2, _>(|_| {
            let id = game
                .scenario_force_battlefield(viewer, "Mountain", true)
                .unwrap();
            let object = game.permanent_object(id).unwrap();
            game.move_object(object, ZoneType::Graveyard);
            object
        });
        game.scenario_force_card_in_hand(viewer, "Lightning Bolt")
            .unwrap();
        let spell = *game
            .state
            .zones
            .zone_objects(ZoneType::Hand, viewer)
            .last()
            .unwrap();
        game.state[spell].spell_effects = vec![Effect::gain_life(
            ObjectSelector::Paid(How::Tapped).property(ObjectProperty::ManaValue, Aggregate::Sum),
        )]
        .into();
        game.scenario_refresh_priority().unwrap();
        *game.state.cast_caller_mut() = Some(Box::new(SuspendedResolution {
            execution: Frame {
                results: Some(Box::new(crate::flow::decision::FrameResults {
                    moved_from: departed.into_iter().map(RetainedDeparture::new).collect(),
                    ..Default::default()
                })),
                ..Frame::new(viewer, Vec::new())
            }
            .into(),
            decision: Decision::Surveil {
                player: viewer,
                looked: Vec::new(),
                graveyard: Vec::new(),
            },
        }));

        let (object, cast) = game
            .announce_spell_on_stack(viewer, spell, CastChoices::default())
            .unwrap();
        let mut receipt = PaymentReceipt::default();
        receipt.contribute(departed[1], How::Tapped, Toward::Waterbend);
        game.pending_choice = Some(PendingChoice::Pay {
            player: viewer,
            payment: Box::new(Payment {
                stage: Default::default(),
                operation: Operation::Spell {
                    object,
                    cast,
                    next_spell_costs: Vec::new(),
                    latched_static: None,
                },
                owed: vec![CostComponent::Mana {
                    cost: ManaCost::parse("{1}"),
                    help: Default::default(),
                }],
                receipt,
                evidence_batches: Vec::new(),
            }),
        });

        let mut frames = game.continuation_frames(viewer);
        let caller = frames
            .iter()
            .position(|frame| frame.kind == kind::RESOLUTION)
            .unwrap();
        let announcement = frames
            .iter()
            .position(|frame| frame.kind == kind::ANNOUNCEMENT)
            .unwrap();
        assert!(caller < announcement);
        let definition = default_content_pack().definition_id("Mountain").unwrap().0;
        for (index, count) in [(caller, 2), (announcement, 1)] {
            let frame = &frames[index];
            assert_eq!(
                frame
                    .effect_execution
                    .iter()
                    .filter(|&&token| token == label("last known characteristics"))
                    .count(),
                count,
            );
            assert_eq!(
                referenced_definition(frame, "pre-event object"),
                Some(definition)
            );
        }

        game.project_effect_execution(&game.view(viewer).unwrap(), &mut frames, true)
            .unwrap();
        for (index, count) in [(caller, 2), (announcement, 1)] {
            let frame = &frames[index];
            assert!(frame
                .effect_execution_description
                .as_deref()
                .unwrap()
                .contains("last known characteristics:"));
            assert_eq!(
                frame
                    .effect_execution_summary
                    .iter()
                    .filter(|line| line.starts_with("Last known Mountain:"))
                    .count(),
                count,
            );
        }
    }

    #[test]
    fn last_known_damage_trigger_projects_its_amount_and_departed_source_together() {
        use crate::state::{
            ability::{Aggregate, ObjectProperty, TriggerCondition},
            card::PrintedCharacteristics,
            game_object::AbilitySource,
            stack_object::{StackObject, TriggeredAbilityOnStack},
        };
        use std::sync::Arc;

        let viewer = PlayerId(0);
        let mut game = mountain_game(554);
        game.keep_opening_hands();
        let permanent = game
            .scenario_force_battlefield(viewer, "Mountain", true)
            .unwrap();
        let object = game.state.permanents[permanent].as_ref().unwrap().object;
        let definition = game.state[object].definition_id;
        game.move_object(object, ZoneType::Graveyard);
        let id = game.state.id_gen_mut().next_id();
        let face = Arc::new(PrintedCharacteristics {
            abilities: vec![TriggeredAbility {
                condition: TriggerCondition::DealsDamage {
                    kind: DamageKind::Any,
                    source: TriggerSubject::This,
                    to: DamageRecipientFilter::Any,
                    per: Per::Batch,
                    min_amount: None,
                    max_amount: None,
                    equal_to_recipient_toughness: false,
                },
                intervening_if: None,
                program: vec![Effect::draw_cards(
                    ObjectSelector::This.property(ObjectProperty::ManaValue, Aggregate::Sum),
                )]
                .into(),
            }],
            ..Default::default()
        });
        game.state
            .stack_objects_mut()
            .push(StackObject::TriggeredAbility(TriggeredAbilityOnStack {
                bound: crate::state::bound_program::BoundProgram::printed_trigger(
                    &face,
                    0,
                    &[],
                    None,
                )
                .unwrap(),
                source_face: Some(face),
                source_transforms: 0,
                id,
                source_definition_id: Some(definition),
                answers: Default::default(),
                occurrence: TriggerOccurrence {
                    triggering_amount: 3,
                    spent: PaymentReceipt::default(),
                    ..TriggerOccurrence::new(viewer, Some(AbilitySource::exact(object)), 0)
                },
            }));

        let mut frames = game.continuation_frames(viewer);
        let [frame] = frames.as_slice() else {
            panic!("one stacked damage trigger");
        };
        assert!(frame
            .effect_execution
            .windows(2)
            .any(|part| part == [label("DamageEvent::Amount"), (TokenKind::Integer as u16, 3),]));
        assert!(frame
            .effect_execution
            .contains(&label("last known characteristics")));
        game.project_effect_execution(&game.view(viewer).unwrap(), &mut frames, true)
            .unwrap();
        assert!(frames[0].effect_execution_summary[0].starts_with("Last known Mountain:"));
    }

    #[test]
    fn suspended_chosen_instruction_keeps_the_departed_payers_snapshot() {
        let viewer = PlayerId(0);
        let mut game = mountain_game_with(554, &["Gray Ogre", "Hill Giant"]);
        game.keep_opening_hands();
        let payer = game
            .scenario_force_battlefield(viewer, "Gray Ogre", true)
            .unwrap();
        let payer = game.permanent_object(payer).unwrap();
        let definition = game.state[payer].definition_id.0;
        game.move_object(payer, ZoneType::Graveyard);
        let recipient = game
            .scenario_force_battlefield(viewer, "Hill Giant", true)
            .unwrap();

        let kind = CounterKind::PlusOnePlusOne;
        let mut effect = Frame::new(
            viewer,
            vec![Effect::PutCounters {
                on: ObjectSelector::chosen(CardPredicate::creature()),
                kind,
                amount: ObjectSelector::Paid(How::Sacrificed)
                    .property(ObjectProperty::Toughness, Aggregate::Sum),
            }],
        );
        effect
            .env_mut()
            .spent
            .contribute(payer, How::Sacrificed, Toward::Printed);
        game.run_execution(effect).unwrap();
        let suspended = game.state.suspended_decision.as_ref().unwrap();
        assert!(!suspended.execution.has_work());
        assert!(matches!(suspended.decision, Decision::ChooseObject { .. }));
        game.publish_action_space(game.suspended_decision_action_space().unwrap());

        let frames = game.continuation_frames(viewer);
        let [frame, obligation] = frames.as_slice() else {
            panic!("one resolution frame and its choice");
        };
        assert_eq!(frame.kind, kind::RESOLUTION);
        assert_eq!(referenced_definition(frame, "paid by"), Some(definition));
        assert_eq!(
            referenced_definition(frame, "pre-event object"),
            Some(definition)
        );
        assert!(frame
            .effect_execution
            .contains(&label("last known characteristics")));
        assert!(obligation
            .effect_execution
            .contains(&label("chosen instruction")));

        let context = game.decision_context(viewer).unwrap();
        assert!(context.pending.iter().any(|line| {
            line.starts_with("Last known Gray Ogre:") && line.contains("toughness 2")
        }));

        game.execute_decision_action(&crate::agent::action::Action::SelectCard {
            player: viewer,
            object: game.permanent_object(recipient).unwrap(),
        })
        .unwrap();
        assert_eq!(game.characteristics(recipient).toughness, 5);
    }

    #[test]
    fn resolution_payment_branch_reads_the_resolvers_receipt() {
        use crate::{flow::payment::PaymentProgress, state::mana::ManaCost};

        let viewer = PlayerId(0);
        let mut game = mountain_game_with(554, &["Gray Ogre", "Hill Giant"]);
        game.keep_opening_hands();
        let [original, resolving] = ["Gray Ogre", "Hill Giant"].map(|name| {
            let permanent = game.scenario_force_battlefield(viewer, name, true).unwrap();
            let object = game.permanent_object(permanent).unwrap();
            game.move_object(object, ZoneType::Graveyard);
            object
        });
        let cost = ManaCost::parse("{1}");
        let mut payment = PaymentProgress::new(
            viewer,
            vec![CostComponent::Mana {
                cost: cost.clone(),
                help: Default::default(),
            }],
            vec![Effect::gain_life(
                ObjectSelector::Paid(How::Tapped)
                    .property(ObjectProperty::Toughness, Aggregate::Sum),
            )],
            Vec::new(),
        );
        payment
            .receipt
            .contribute(resolving, How::Tapped, Toward::Waterbend);
        let mut frame = Frame::new(viewer, Vec::new());
        frame
            .env_mut()
            .spent
            .contribute(original, How::Tapped, Toward::Printed);
        game.state.players[viewer.0].mana_pool = Mana::parse("WR").into();

        for decision in [
            Decision::Payment(payment.clone()),
            Decision::ManaSpend {
                player: viewer,
                cost,
                spent: PaymentReceipt::default(),
                completion: Box::new(SpendCompletion::Resolution(payment)),
            },
        ] {
            game.continue_resolution(frame.clone(), Some(decision))
                .unwrap();
            game.publish_action_space(game.suspended_decision_action_space().unwrap());
            let frames = game.continuation_frames(viewer);
            let [frame, obligation] = frames.as_slice() else {
                panic!("one resolution frame and its payment");
            };
            let pack = default_content_pack();
            assert_eq!(
                referenced_definition(frame, "pre-event object"),
                Some(pack.definition_id("Gray Ogre").unwrap().0)
            );
            assert_eq!(
                referenced_definition(obligation, "paid by"),
                Some(pack.definition_id("Hill Giant").unwrap().0)
            );
            assert!(obligation.effect_execution.contains(&label("if paid")));
            assert!(!obligation
                .effect_execution
                .contains(&label("last known characteristics")));
        }

        game.execute_decision_action(&crate::agent::action::Action::ChooseMode {
            player: viewer,
            mode: 0,
        })
        .unwrap();
        assert_eq!(game.state.players[viewer.0].life, 22);
    }

    #[test]
    fn suspended_exile_named_retains_only_catalog_names_in_tokens() {
        let viewer = PlayerId(0);
        for (name, token) in [
            ("Mountain", (TokenKind::Text as u16, name_value("Mountain"))),
            ("Aboshan, Cephalid Emperor", (TokenKind::Null as u16, 0)),
        ] {
            let mut game = mountain_game(0);
            game.keep_opening_hands();
            let effects = vec![
                Effect::scry(1),
                Effect::ExileNamed {
                    name: name.into(),
                    player: crate::state::ability::PlayerSelector::EachOpponent,
                    count: Some(1),
                    draw_for_hand_exiled: false,
                },
            ];
            let mut frame = Frame::new(viewer, effects.clone());
            frame.env_mut().program = effects;
            game.run_execution(frame).unwrap();
            game.publish_action_space(game.suspended_decision_action_space().unwrap());
            let mut frames = game.continuation_frames(viewer);
            game.project_effect_execution(&game.view(viewer).unwrap(), &mut frames, true)
                .unwrap();
            let frame = frames
                .iter()
                .find(|frame| frame.kind == 5)
                .expect("suspended scry");
            let payload = [
                (TokenKind::Variant as u16, name_value("Effect::ExileNamed")),
                (TokenKind::Field as u16, name_value("name")),
                token,
            ];
            for tokens in [&frame.program, &frame.effect_execution] {
                assert!(tokens.windows(payload.len()).any(|part| part == payload));
            }
            assert!(frame.program_description.as_deref().unwrap().contains(name));
            assert!(frame
                .effect_execution_summary
                .iter()
                .any(|line| line.contains(name)));
        }
    }

    #[test]
    fn entry_attachment_uses_a_visible_reference() {
        let viewer = PlayerId(0);
        let mut game = mountain_game(3034);
        let permanent = game
            .scenario_force_battlefield(viewer, "Mountain", true)
            .unwrap();
        let object = game.state.permanents[permanent].as_ref().unwrap().object;
        for (attachment, reference) in [
            (
                AttachmentTarget::Permanent(object),
                game.view_for_seat(viewer).reference(object),
            ),
            (
                AttachmentTarget::of_player(PlayerId(1)),
                VisibleReference::player(1),
            ),
        ] {
            let frame = projected_frame(&game, |out| {
                out.entry(&ZoneEntry {
                    attached_to: Some(attachment),
                    ..Default::default()
                })
            });
            let label = (TokenKind::Text as u16, name_value("enters attached to"));
            assert!(frame
                .effect_execution
                .windows(2)
                .any(|pair| pair == [label, (TokenKind::Integer as u16, 1)]));
            assert_eq!(frame.effect_execution_references[0], reference);
        }
    }

    /// A modal back face entering is not a transformation (CR 712.9,
    /// 712.10), and each entry form records only its own historical key:
    /// `manifested`, `transformed`, `modal_back` or the `meld` pair.
    #[test]
    fn an_entry_face_reads_and_records_only_its_own_form() {
        let game = mountain_game(712_11);
        let modal = entry_notes(&game, EntryFace::ModalBack);
        assert!(modal.iter().any(|note| note == "enters back face up: true"));
        assert!(!modal
            .iter()
            .any(|note| note.starts_with("enters transformed")));
        assert_eq!(
            entry_notes(&game, EntryFace::Transformed),
            ["effect execution: true", "enters transformed: true"]
        );
        assert!(entry_notes(&game, EntryFace::Front).is_empty());

        // Each form records only its historical key, where the old fields
        // sat: between `face_down` and the end of this default entry.
        let bytes = |face| {
            serde_json::to_string(&ZoneEntry {
                face,
                ..Default::default()
            })
            .unwrap()
        };
        let library = game
            .state
            .zones
            .zone_objects(ZoneType::Library, PlayerId(0));
        let partner = game.state.card_of(library[0]).unwrap();
        let partner_index = serde_json::to_string(&partner).unwrap();
        let front = bytes(EntryFace::Front);
        let with = |keys: &str| front.replace(r#""transformed":false"#, keys);
        assert!(front.ends_with(r#""face_down":false,"transformed":false}"#));
        assert_eq!(bytes(EntryFace::Transformed), with(r#""transformed":true"#));
        assert_eq!(
            bytes(EntryFace::ModalBack),
            with(r#""transformed":false,"modal_back":true"#)
        );
        assert_eq!(
            bytes(EntryFace::FaceDown),
            with(r#""manifested":true,"transformed":false"#)
        );
        assert_eq!(
            bytes(EntryFace::Melded {
                partner,
                result: CardDefId(7),
            }),
            with(&format!(
                r#""transformed":false,"meld":[{partner_index},7]"#
            ))
        );
    }
}
