#!/bin/sh
set -eu
d=$(mktemp -d); cd "$d"
cat > a.cpp <<'EOC'
/**
 * Adds two numbers.
 *
 * Second paragraph with @c code word.
 *
 * @code
 * int x = add(1, 2);
 * @endcode
 * @param a first
 * @return sum
 */
int add(int a, int b);
EOC
cat > Doxyfile <<'EOC'
INPUT = a.cpp
GENERATE_HTML = NO
GENERATE_LATEX = NO
GENERATE_XML = YES
XML_PROGRAMLISTING = YES
EXTRACT_ALL = YES
QUIET = YES
EOC
doxygen --version
doxygen Doxyfile

xmllint --format xml/a_8cpp.xml | sed -n '/<memberdef/,/<\/memberdef>/p'
grep -c '<para>' xml/a_8cpp.xml
grep -q '<programlisting>' xml/a_8cpp.xml && grep -q 'add(1,<sp/>2)' xml/a_8cpp.xml && echo "SMOKE OK doxygen"
