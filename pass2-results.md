mini-heart, same locks, sccache, debug 1 job and release 2. 14 MKM/M21, 3 reads_cast_move, 9 target/subject checks passed including Coveted Jewel, Trouble in Pairs, Yuriko and Spinneret. Existing unused imports in mkm.rs.
All non-timing fields and digests exact (results2.py, plus pass2-isolated vs states-tomik). 133 combined and 97 control rows including digests. N=64 attack/resolve µs:
- Tomik combined 53.08/32.00 -> 57.75/35.46, a wall time miss. Voja and Melek also slower. Isolated Tomik 52.29/30.63 with sizes 4,8,16,32,64.
- Mangara in eight-Opt pair 55.08/32.58 -> 54.79/30.75.
- Keep based on paired same-machine /usr/bin/time -l of old/new 12,000 fork + Env::step Tomik N=64 probes, identical d880b928… and retired instructions 8,880,327,970 -> 8,257,841,078 (-7.0%). pass2-mkm-tomik.sample vs opt-mkm-tomik.sample shows for_each_attack_match 74/217 -> 61/297 Game::step samples and check_intervening_if 24 -> 9.
- Uninstrumented bench_steps 26,329,442,626 instructions, 2.948s, bench_search 286,673,657,299 instructions 36.711s worst 0.871s. No general throughput claim. Paired Linux Engine Budget stays in CI.
