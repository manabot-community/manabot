from pathlib import Path
for name in ['zones','proposed_event']:
 p=Path('managym/src/flow/'+name+'.rs')
 s=p.read_text()
 Path('.lf/scratch/'+name+'.rs').write_text(s)
 if name=='zones':
  s=s.replace('if entered_permanent.is_some()\n            && self','if entered_permanent.is_some() && !context.batch_entries\n            && self')
 else:
  s=s.replace('pub known_creature: bool,','pub known_creature: bool,\n    pub batch_entries: bool,')
  s=s.replace('let known_creature = self.plain_attacking_tokens(batch);','''let known_creature = self.plain_attacking_tokens(batch);
        let batch_entries = matches!(batch.binding, EventBinding::Created { .. })
            && batch.events.len() > 1
            && self.history_reads().reads(super::history_reads::HistoryMask::ENTERED_PERMANENTS);''')
  s=s.replace('let mut context = MoveContext {','let mut context = MoveContext {\n                batch_entries,')
  s=s.replace('        // Cards put on the bottom "in a random order"', '''        if batch_entries {
            let entries: Vec<_> = results.iter()
                .flat_map(|result| result.arrivals())
                .filter_map(|object| self.snapshot_current_permanent(object))
                .collect();
            for entry in entries {
                self.state.record_entry_characteristics(entry);
            }
        }
        // Cards put on the bottom "in a random order"''')
 p.write_text(s)
