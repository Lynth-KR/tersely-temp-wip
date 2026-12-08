#!/bin/sh
set -eu
d=$(mktemp -d); cd "$d"
cat > B.scala <<'EOC'
package p

object O {
  /** Adds two numbers.
   *
   *  Second paragraph with `code`.
   *
   *  {{{
   *  add(1, 2)
   *  }}}
   *
   *  @param a first
   *  @return sum
   */
  def add(a: Int, b: Int): Int = a + b
}
EOC
java -version 2>&1 | head -1
echo "== scaladoc 3 (markdown syntax)"
mkdir cls3 out3 out3w out2
scalac3 -classpath "$(cat /opt/scala3-cp.txt)" -d cls3 B.scala
scaladoc3 -d out3 -project smoke -classpath "$(cat /opt/scala3-cp.txt)" cls3 2>&1 | tail -3
grep -rl 'Second paragraph' out3 | head -3
grep -rh -o 'Adds two numbers[^<]*' out3 | head -2
grep -rq 'Second paragraph' out3 && echo "SMOKE OK scaladoc3"
echo "== scaladoc 3 (wiki syntax)"
scaladoc3 -d out3w -project smoke -comment-syntax wiki -classpath "$(cat /opt/scala3-cp.txt)" cls3 2>&1 | tail -3
grep -rq 'Second paragraph' out3w && echo "SMOKE OK scaladoc3 wiki"
echo "== scaladoc 2.13"
scaladoc2 -classpath "$(cat /opt/scala2-cp.txt)" -d out2 B.scala 2>&1 | tail -3
grep -rh -o 'Adds two numbers[^<]*' out2 | head -2
grep -rq 'Second paragraph' out2 && echo "SMOKE OK scaladoc2"
