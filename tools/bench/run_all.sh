#!/bin/bash
# Every tier on both servers, one at a time, alternating them: run_all.sh <results dir> [repetitions]
cd "$(dirname "$0")"
out=${1:-results}; reps=${2:-2}
mkdir -p "$out"
for rep in $(seq "$reps"); do
    for players in 0 10 25 50 100; do
        for kind in original rust; do
            name="$out/$kind-$players-$rep"
            echo "$(date +%T) $name"
            [ "$players" = 0 ] && standing=60 || standing=30
            python3 bench.py "$kind" "$players" "$name.json" --standing "$standing" --active 90 >"$name.out" 2>&1 || tail -3 "$name.out"
            sleep 3
        done
    done
done
echo ALLDONE
