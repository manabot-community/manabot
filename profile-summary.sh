for f in "$@"; do
echo "$f"
grep -m1 main-thread "$f"
grep -A15 'Sort by top' "$f" | tail -15 | sed -E 's/::h[0-9a-f]{16}//;s/.*::([^:]+)  \(in /\1 (in /;s/ +\(in [^)]*\) +/ /'
done
