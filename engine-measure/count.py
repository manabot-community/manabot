from pathlib import Path
import sys
root=Path(sys.argv[1])/'managym'
p=root/'src/flow/statics.rs'
s=p.read_text()
s+="""
pub static COUNTS: [std::sync::atomic::AtomicUsize; 13] = [const { std::sync::atomic::AtomicUsize::new(0) }; 13];
pub fn hit(i: usize) { COUNTS[i].fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
"""
start=s.index('fn stack_spell_has_added_subtypes')
end=s.index('    fn object_added_subtypes',start)
scan=s[start:end].replace('self.state.stack_objects.iter().any','''hit(0);
        if self.state.effects.is_empty() {hit(1);}
        if self.state.stack_objects.is_empty() {hit(2);}
        if self.state.effects.is_empty() || self.state.stack_objects.is_empty() {hit(3);}
        let found = self.state.stack_objects.iter().any''').replace('        })','''        });
        if found { hit(4); }
        found''')
s=s[:start]+scan+s[end:]
key='let added_subtypes = if reads_subtypes && !hidden {'
assert s.count(key)==1
s=s.replace(key,key+'''
                hit(5);
                if creature_types.iter().all(Vec::is_empty) {
                    hit(6);
                    if self.state.effects.is_empty() { hit(7); }
                    if self.state.effects.on_count(id)==0 {hit(8);}
                }
                if self.object_added_subtypes(id).next().is_some(){hit(9);}''')
p.write_text(s)
p=root/'src/flow/tick.rs'
s=p.read_text()
key="                // CR 502.4, 503.1a:"
assert s.count(key)==1
p.write_text(s.replace(key,'''                super::statics::hit(10);
                if self.state.pending_events.is_empty(){super::statics::hit(11);}
                if self.state.pending_events.iter().any(|e| matches!(e,GameEvent::PermanentUntapped { .. })){super::statics::hit(12);}
'''+key))
for name in ['bench_steps','bench_search']:
    p=root/f'examples/{name}.rs'
    s=p.read_text()
    i=s.index('\n}',s.index('fn main('))+1
    p.write_text(s[:i]+'    eprintln!("{:?}", managym::flow::statics::COUNTS);\n'+s[i:])
