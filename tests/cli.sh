#!/bin/sh
# cli.sh IZC: the command keeps what goes in, touches nothing it was not asked to, and says when it fails.
set -eu
izc=$1 dir=$(mktemp -d); trap 'rm -rf "$dir"' EXIT; cd "$dir"
fails() { if "$@" 2>/dev/null; then echo "should have failed: $*"; exit 1; fi; }
same() { cmp "$1" "$2"; }

i=0; while [ $i -lt 9000 ]; do echo "line $((i * 7919 % 1000)) of $i, status $((i % 7))"; i=$((i + 1)); done > small
for k in 1 2 3 4 5 6 7 8; do cat small small small small; echo "$k"; done > large; : > empty; head -c 1048576 large > exact
for f in small large empty exact; do
    for options in "" "-0 --raw" "--fast=3" "-9 --light -T1" "-12 -T3 --long" "-3 --no-check -w12"; do
        "$izc" -q -f $options $f; "$izc" -q -t $f.izc; "$izc" -dc $f.izc | cmp - $f; "$izc" $options < $f | "$izc" -d | cmp - $f
    done
done
chmod 640 small; touch -t 202001020304 small; "$izc" -qf small; cp small kept; rm small; "$izc" -qd small.izc; same small kept; [ "$(ls -l small | cut -c1-10)" = "-rw-r-----" ]; [ ! small -nt small.izc ] && [ ! small -ot small.izc ]
cat small.izc large.izc > both.izc; "$izc" -dc both.izc > both; cat small large | cmp - both                     # Frames follow one another.
echo mine > small.izc; fails "$izc" -q small; [ "$(cat small.izc)" = mine ]; "$izc" -qf small                      # Nothing is overwritten unasked,
head -c 2000 large.izc > cut.izc; fails "$izc" -q -d cut.izc; [ ! -e cut ]; echo old > cut; fails "$izc" -qdf cut.izc; [ "$(cat cut)" = old ]  # nor by what fails.
head -c 5000 /dev/zero > zeros.izc; fails "$izc" -q -t zeros.izc; fails "$izc" -q -t empty; fails "$izc" -q missing; fails "$izc" -q -d small; fails "$izc" --no-such-option small; fails "$izc" -13 small
fails "$izc" -q missing small -f; "$izc" -t small.izc 2>/dev/null                                                  # One failure does not stop the rest.
cp small self; "$izc" -qf -o self self; "$izc" -dc self | cmp - small; cp large gone; "$izc" -q --rm gone; [ ! -e gone ]; "$izc" -qd --rm gone.izc; same gone large; [ ! -e gone.izc ]
cp small self; "$izc" -qf --rm -o self self; "$izc" -dc self | cmp - small; "$izc" -q --rm -o /dev/null small; "$izc" -q --rm -c small > /dev/null; [ -e small ]  # An input that is the only copy stays,
echo mine > new.izc.partial; fails "$izc" -q -o new.izc small; [ "$(cat new.izc.partial)" = mine ]; rm new.izc.partial      # and so does a stranger's file.
mkdir many; i=0; while [ $i -lt 300 ]; do printf '{"id": %d, "name": "user %d", "roles": ["reader", "writer"], "active": %d}\n' $((i * 7919)) $((i * 31 % 977)) $((i % 2)) > many/$i; i=$((i + 1)); done
"$izc" -q --train -o dictionary --size=8000 many/*; "$izc" -q -D dictionary many/7 many/8; "$izc" -q -D dictionary -t many/7.izc; fails "$izc" -q -t many/7.izc; "$izc" -D dictionary -dc many/7.izc | cmp - many/7
"$izc" -q many/9; [ "$(wc -c < many/7.izc)" -lt "$(wc -c < many/9.izc)" ]
sed 's/line 77 /line 78 /' large > newer; "$izc" -q -D large newer; "$izc" -D large -dc newer.izc | cmp - newer     # An older version.
[ -z "$(find . -name '*.partial')" ]; "$izc" -b small | grep -q ratio; "$izc" --version | grep -q izc
echo ok
