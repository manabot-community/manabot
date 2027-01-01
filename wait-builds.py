from contextlib import closing
import select, sys, time
ids=set(map(int,sys.argv[1:]))
with closing(select.kqueue()) as q:
 for pid in ids.copy():
  try:
   q.control([select.kevent(pid, filter=select.KQ_FILTER_PROC,flags=select.KQ_EV_ADD|select.KQ_EV_ONESHOT,fflags=select.KQ_NOTE_EXIT)],0,0)
  except ProcessLookupError: ids.remove(pid)
 deadline=time.monotonic()+720
 while ids:
  print('Waiting on existing jobs',sorted(ids),flush=True)
  exits=q.control(None,len(ids),max(0,deadline-time.monotonic()))
  if not exits: raise SystemExit('timeout')
  ids.difference_update(e.ident for e in exits)
