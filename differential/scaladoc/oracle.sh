#!/bin/sh
# Documents the stand-ins in /work with a Scaladoc, and writes a tar of the pages of the objects `O<n>` to the output.
# `oracle.sh markdown` runs Scala 3 with its default syntax, and `oracle.sh wiki` runs Scala 2.13.
# The compiler and the doc tool write to the error output.
set -u
mode=$1
mkdir -p /tmp/w/classes /tmp/w/out
cd /tmp/w
if [ "$mode" = markdown ]; then
  scalac3 -color:never -nowarn -classpath "$(cat /opt/scala3-cp.txt)" -d classes /work/*.scala 1>&2 || exit 3
  scaladoc3 -d out -project P -classpath "$(cat /opt/scala3-cp.txt)" classes 1>&2 || exit 4
else
  scaladoc2 -nowarn -classpath "$(cat /opt/scala2-cp.txt)" -d out /work/*.scala 1>&2 || exit 4
fi
find out -name 'O[0-9]*.html' | tar -cf - -T -
