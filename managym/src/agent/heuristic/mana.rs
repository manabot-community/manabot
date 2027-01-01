//! Estimate which printed costs the visible pool and untapped sources can cover.

use super::{
    knowledge::{mana_bits, profile, Profile},
    value,
};
use crate::agent::observation::PermanentData;
use crate::state::card::{fixed_tap, ActivatedAbilityDefinition, ActivationZone, Keyword};
use crate::state::mana::{Color, Mana as ManaOutput, ManaCost};

pub(super) fn printed(p: &PermanentData) -> Option<&'static Profile> {
    if p.abilities_lost || p.face_down {
        return None;
    }
    profile(p.registry_key, 0)
}

fn projected(p: &PermanentData) -> &[ActivatedAbilityDefinition] {
    if p.abilities_lost {
        &p.remaining_activations
    } else {
        &p.granted_mana_activations
    }
}

pub(super) fn battlefield_activations(
    p: &PermanentData,
) -> impl Iterator<Item = &ActivatedAbilityDefinition> + Clone {
    printed(p)
        .into_iter()
        .flat_map(|prof| &prof.printed.activated_abilities)
        .chain(projected(p))
        .filter(|a| a.zone == ActivationZone::Battlefield)
}

pub(super) fn permanent_mana_colors(p: &PermanentData) -> u8 {
    let colors = printed(p).map_or(0, |prof| prof.mana_colors);
    projected(p)
        .iter()
        .filter(|a| {
            a.zone == ActivationZone::Battlefield
                && !a.restrictions.requires_priority()
                && a.taps_source()
                && a.mana_cost.mana_value == 0
        })
        .filter_map(|ability| ability.mana_choices())
        .flatten()
        .fold(colors, |bits, mana| bits | mana_bits(&mana))
}

pub(super) fn can_pay_tap_cost(p: &PermanentData) -> bool {
    !p.tapped && (!value::is_creature(p) || !p.is_summoning_sick || p.keywords.has(Keyword::Haste))
}

pub(super) fn fixed_mana_output(p: &PermanentData) -> Option<ManaOutput> {
    if !can_pay_tap_cost(p) {
        return None;
    }
    let fixed = printed(p).map_or(&[][..], |prof| prof.printed.mana_abilities.as_slice());
    let activations = battlefield_activations(p);
    // With another mana ability the heuristic must rank individual offers.
    if !fixed.is_empty() && activations.clone().any(|a| a.is_mana_ability()) {
        return None;
    }
    let mana = fixed_tap(fixed, activations)?.mana;
    mana.classes().is_empty().then_some(mana)
}

#[derive(Default)]
pub(super) struct Mana {
    pub(super) total: i32,
    colors: [i32; 6],
    flexible: Vec<u8>,
}

impl Mana {
    pub(super) fn visible(pool: [i32; 6], permanents: &[PermanentData]) -> Self {
        let mut available = Self {
            total: pool.iter().sum(),
            colors: pool,
            flexible: Vec::new(),
        };
        for p in permanents.iter().filter(|p| can_pay_tap_cost(p)) {
            let colors = permanent_mana_colors(p);
            if colors != 0 || p.card_types.is_land && !p.abilities_lost {
                available.total += 1;
                match colors.count_ones() {
                    0 => {}
                    1 => available.colors[colors.trailing_zeros() as usize] += 1,
                    _ => available.flexible.push(colors),
                }
            }
        }
        available
    }

    pub(super) fn fits(&self, first: Price<'_>, second: Price<'_>) -> bool {
        if first.total + second.total > self.total {
            return false;
        }
        let costs = [first.cost, first.kicker, second.cost, second.kicker];
        let fixed: [i32; 6] = std::array::from_fn(|color| {
            costs
                .iter()
                .flatten()
                .map(|cost| {
                    i32::from(cost.cost[color])
                        + i32::from(cost.phyrexian.get(color).copied().unwrap_or_default())
                })
                .sum()
        });
        let hybrid = || {
            costs
                .iter()
                .flatten()
                .flat_map(|cost| cost.hybrid.iter())
                .map(|[a, b]| a.bit() | b.bit())
        };
        if hybrid().next().is_none() && fixed.iter().zip(self.colors).all(|(&n, have)| n <= have) {
            return true;
        }
        // Hall's condition for the pip-to-source matching. All pips whose
        // payment colors lie in a subset must fit sources offering that subset.
        // There are at most 63 subsets, regardless of the number of sources.
        let mut colors = hybrid().fold(0, |all, pip| all | pip);
        for (i, (&want, have)) in fixed.iter().zip(self.colors).enumerate() {
            if want > have {
                colors |= 1 << i;
            }
        }
        // A color with only fixed demand and enough fixed output cannot
        // constrain any remaining matching once those fixed pips are paid.
        let mut subset = colors;
        while subset != 0 {
            let mut balance = self.flexible.iter().filter(|&&m| m & subset != 0).count() as i32;
            for (i, (&want, have)) in fixed.iter().zip(self.colors).enumerate() {
                if subset & (1 << i) != 0 {
                    balance += have - want;
                }
            }
            if balance < hybrid().filter(|&pip| pip & subset == pip).count() as i32 {
                return false;
            }
            subset = (subset - 1) & colors;
        }
        true
    }

    pub(super) fn color_capacity(&self, color: Color) -> i32 {
        self.colors[color as usize]
            + self
                .flexible
                .iter()
                .filter(|&&source| source & color.bit() != 0)
                .count() as i32
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Price<'a> {
    pub(super) cost: Option<&'a ManaCost>,
    pub(super) kicker: Option<&'a ManaCost>,
    pub(super) total: i32,
}

impl<'a> Price<'a> {
    pub(super) fn printed(cost: &'a ManaCost) -> Self {
        Self {
            cost: Some(cost),
            kicker: None,
            total: i32::from(cost.mana_value),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heuristic_mana_cannot_spend_one_flexible_source_twice() {
        let red = ManaCost::parse("{R}");
        let blue = ManaCost::parse("{U}");
        let hybrid = ManaCost::parse("{U/R}");
        let mut mana = Mana {
            total: 2,
            colors: [0, 0, 0, 0, 0, 1],
            flexible: vec![Color::Red.bit() | Color::Blue.bit()],
        };
        assert!(!mana.fits(Price::printed(&red), Price::printed(&blue)));
        assert!(!mana.fits(Price::printed(&red), Price::printed(&hybrid)));
        mana.colors[Color::Blue as usize] += 1;
        assert!(mana.fits(Price::printed(&red), Price::printed(&hybrid)));
    }
}
