from pathlib import Path
def edit(name,*changes):
 p=Path('managym/src/flow/'+name+'.rs')
 s=p.read_text()
 for a,b in changes:
  assert a in s,a
  s=s.replace(a,b)
 p.write_text(s)
edit('resolution',('TargetNames','TargetLookups'),('target_names','target_lookups'))
edit('statics',('TargetNames','TargetLookups'),('target_names','target_lookups'),('pub(crate) struct TargetLookups {','''pub(crate) struct TargetLookups {
    pub(super) mana: super::mana::IndirectMana,'''),('matches_view(self, id, predicate, board.view(id), source)','''super::layers::matches_target_view(self, id, predicate, board.view(id), source, target_lookups.map(|index| &index.mana))'''))
edit('layers',('mana::PaymentProfileBuilder','mana::{IndirectMana, PaymentProfileBuilder}'),
('live_predicate_view(self.input.game(), id, view)','live_predicate_view(self.input.game(), id, view, None)'),
('    live_predicate_view(game, id, view).is_some_and(|view|','''    matches_target_view(game, id, p, view, source, None)
}

pub(super) fn matches_target_view(
    game: &Game, id: PermanentId, p: &CardPredicate, view: &Characteristics,
    source: Option<PredicateSource<'_>>, mana: Option<&IndirectMana>,
) -> bool {
    live_predicate_view(game, id, view, mana).is_some_and(|view|'''),
('live_predicate_view(game, id, view).is_some_and(|mut','live_predicate_view(game, id, view, None).is_some_and(|mut'),
("    view: &'a Characteristics,\n) -> Option<CharacteristicView<'a>> {\n    let permanent", "    view: &'a Characteristics,\n    mana: Option<&'a IndirectMana>,\n) -> Option<CharacteristicView<'a>> {\n    let permanent"),
('DerivedStatus::Live {\n            game,','DerivedStatus::Live {\n            mana,\n            game,'),
("    Live {\n        game: &'a Game,", "    Live {\n        mana: Option<&'a IndirectMana>,\n        game: &'a Game,"),
('let Self::Live { game, id, view, .. } = self else','let Self::Live { game, id, view, mana, .. } = self else'),
('''        let mut indirect = false;
        game.collect_view_mana_types(*id, view, &mut types, &mut |_, _| indirect = true);
        if indirect {
            types = game.permanent_producible_mana_types_on(&game.layer_board(), [*id]);
        }''','''        let mut indirect = crate::state::mana::ManaTypeSet::EMPTY;
        game.collect_view_mana_types(*id, view, &mut types, &mut |source, predicate| {
            indirect.insert(game.indirect_mana_types(source, predicate, *mana));
        });
        types.insert(indirect);'''))
edit('mana',('impl Game {','''/// Completed CR 106.7 queries for one immutable target list.
#[derive(Default)]
pub(super) struct IndirectMana(std::cell::RefCell<Vec<(PlayerId, CardPredicate, ManaTypeSet)>>);

impl Game {'''),
('''            ManaTypeSource::CouldProduce(predicate) => {
                let board = self.layer_board();
                let sources = board
                    .matching_permanents(self, frame.actor, predicate, Asker::Frame(frame))
                    .map(|(id, _)| id);
                types = self.permanent_producible_mana_types_on(&board, sources);
            }''','''            ManaTypeSource::CouldProduce(predicate) => {
                types = self.indirect_mana_types(frame, predicate, None);
            }'''),
('    /// CR 106.7: union the outputs', '''    pub(super) fn indirect_mana_types(
        &self,
        frame: &Frame,
        predicate: &CardPredicate,
        cache: Option<&IndirectMana>,
    ) -> ManaTypeSet {
        // Type-line and color tests cannot depend on the asking object's identity or X.
        let shared = predicate.only_type_line_and_colors();
        let cache = cache.filter(|_| shared);
        if let Some(cache) = cache {
            if let Some((_, _, types)) = cache.0.borrow().iter().find(|(actor, p, _)| *actor == frame.actor && p == predicate) {
                return *types;
            }
        }
        let board = self.layer_board();
        let sources = board.matching_permanents(self, frame.actor, predicate, Asker::Frame(frame)).map(|(id, _)| id);
        let types = self.reachable_mana_types(&board, sources, shared.then_some((frame.actor, predicate)));
        if let Some(cache) = cache {
            cache.0.borrow_mut().push((frame.actor, predicate.clone(), types));
        }
        types
    }

    /// CR 106.7: union the outputs'''),
('        let mut sources: SmallVec<[PermanentId; 4]> = sources.into_iter().collect();','''        self.reachable_mana_types(board, sources, None)
    }

    fn reachable_mana_types(
        &self,
        board: &LayerBoard,
        sources: impl IntoIterator<Item = PermanentId>,
        seeded: Option<(PlayerId, &CardPredicate)>,
    ) -> ManaTypeSet {
        let mut sources: SmallVec<[PermanentId; 4]> = sources.into_iter().collect();'''),
('                    // Queue indirect sources','''                    // All matches of the initial query are already queued, even in a cycle.
                    if seeded == Some((source.actor, predicate)) {
                        return;
                    }
                    // Queue indirect sources'''))
