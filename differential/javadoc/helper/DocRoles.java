// SPDX-License-Identifier: MIT
// `DocRoles` prints the role of each source line of the doc comments of Java files, as javac reads them.
//
// Run it as `java DocRoles ROOT...`.
// It walks each ROOT for `.java` files and parses them with the compiler of the JDK, with no attribution.
// It reads the doc comment of each package, class, method, field and enum constant with `DocTrees`.
// It prints one JSON object per source line that has text, with the keys `path`, `line`, `role` and `start`.
// The roles follow ADR 22 of Tersely.
// The markup of a tag, an HTML tag and an HTML comment are markup.
// A description is prose, and `<pre>` and `{@code}` are code.
// `start` is the 1-based character column where the prose starts, and only a row that opens with markup has one.
import com.sun.source.doctree.*;
import com.sun.source.doctree.LiteralTree;
import com.sun.source.doctree.ProvidesTree;
import com.sun.source.doctree.ReturnTree;
import com.sun.source.doctree.UsesTree;
import com.sun.source.tree.*;
import com.sun.source.util.*;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.stream.*;
import javax.tools.*;

public final class DocRoles {
    // The role of one source character.
    // NEUTRAL is the syntax of an inline tag (`{@`, the name and `}`), which decides no role.
    private static final byte NONE = 0, PROSE = 1, CODE = 2, MARKUP = 3, NEUTRAL = 4;

    private final CompilationUnitTree unit;
    private final DocCommentTree doc;
    private final DocSourcePositions positions;
    private final String text;
    private final byte[] roles;
    // The source ranges of the headings that open and close on one line: {start of the start tag, end of the end tag}.
    private final List<int[]> headings = new ArrayList<>();

    private DocRoles(CompilationUnitTree unit, DocCommentTree doc, DocSourcePositions positions, String text) {
        this.unit = unit;
        this.doc = doc;
        this.positions = positions;
        this.text = text;
        this.roles = new byte[text.length()];
    }

    private int start(DocTree tree) {
        return (int) positions.getStartPosition(unit, doc, tree);
    }

    private int end(DocTree tree) {
        return (int) positions.getEndPosition(unit, doc, tree);
    }

    private void fill(int from, int to, byte role) {
        if (from < 0 || to < 0) {
            return;
        }
        for (int i = from; i < to && i < roles.length; i++) {
            roles[i] = role;
        }
    }

    private void fill(DocTree tree, byte role) {
        if (tree != null) {
            fill(start(tree), end(tree), role);
        }
    }

    // `pre` turns the prose of the list into code.
    // The text of a `<pre>` or `<code>` element is code, and the text of a `<table>` is markup.
    private void list(List<? extends DocTree> items, boolean pre) {
        if (items == null) {
            return;
        }
        int pres = pre ? 1 : 0, codes = 0, tables = 0;
        for (int index = 0; index < items.size(); index++) {
            DocTree item = items.get(index);
            byte text = tables > 0 ? MARKUP : pres + codes > 0 ? CODE : PROSE;
            switch (item.getKind()) {
                case TEXT, ENTITY, ERRONEOUS, ESCAPE -> fill(item, text);
                case START_ELEMENT -> {
                    String name = ((StartElementTree) item).getName().toString().toLowerCase(Locale.ROOT);
                    fill(item, MARKUP);
                    switch (name) {
                        case "pre" -> pres++;
                        case "code" -> codes++;
                        case "table" -> tables++;
                        default -> {}
                    }
                    if (name.matches("h[1-6]")) {
                        for (int next = index + 1; next < items.size(); next++) {
                            if (items.get(next) instanceof EndElementTree close
                                    && close.getName().toString().equalsIgnoreCase(name)) {
                                headings.add(new int[] {start(item), end(close)});
                                break;
                            }
                        }
                    }
                }
                case END_ELEMENT -> {
                    fill(item, MARKUP);
                    switch (((EndElementTree) item).getName().toString().toLowerCase(Locale.ROOT)) {
                        case "pre" -> pres = Math.max(0, pres - 1);
                        case "code" -> codes = Math.max(0, codes - 1);
                        case "table" -> tables = Math.max(0, tables - 1);
                        default -> {}
                    }
                }
                case COMMENT, DOC_TYPE -> fill(item, MARKUP);
                default -> {
                    inline(item, pres + codes > 0);
                    if (tables > 0) {
                        fillWhere(start(item), end(item), MARKUP, PROSE, CODE);
                    }
                }
            }
        }
    }

    // Turns the characters of the range that have one of the roles `from` into `to`.
    private void fillWhere(int begin, int stop, byte to, byte... from) {
        for (int i = Math.max(begin, 0); i < stop && i < roles.length; i++) {
            for (byte role : from) {
                if (roles[i] == role) {
                    roles[i] = to;
                }
            }
        }
    }

    private void inline(DocTree tree, boolean pre) {
        byte prose = pre ? CODE : PROSE;
        fill(tree, NEUTRAL);
        switch (tree.getKind()) {
            case CODE -> fill(((LiteralTree) tree).getBody(), CODE);
            case LITERAL -> fill(((LiteralTree) tree).getBody(), prose);
            case LINK, LINK_PLAIN -> {
                LinkTree link = (LinkTree) tree;
                boolean labeled = !link.getLabel().isEmpty();
                fill(link.getReference(), labeled ? MARKUP : CODE);
                list(link.getLabel(), pre);
            }
            case SNIPPET -> {
                SnippetTree snippet = (SnippetTree) tree;
                fill(snippet.getBody(), CODE);
                for (DocTree part : snippet.getAttributes()) {
                    fill(part, MARKUP);
                }
            }
            case INDEX -> {
                IndexTree index = (IndexTree) tree;
                fill(index.getSearchTerm(), prose);
                list(index.getDescription(), pre);
            }
            case SUMMARY -> list(((SummaryTree) tree).getSummary(), pre);
            case RETURN -> list(((ReturnTree) tree).getDescription(), pre);
            case VALUE -> fill(((ValueTree) tree).getReference(), CODE);
            case SYSTEM_PROPERTY -> {
                int from = start(tree), to = end(tree);
                String body = text.substring(from, to);
                int name = body.indexOf("@systemProperty") + "@systemProperty".length();
                fill(from + name, to, CODE);
                fill(to - 1, to, NEUTRAL);
            }
            case UNKNOWN_INLINE_TAG -> list(((UnknownInlineTagTree) tree).getContent(), pre);
            default -> {}
        }
    }

    private void block(DocTree tag) {
        fill(tag, MARKUP);
        switch (tag.getKind()) {
            // A tag that javac rejects is text: its characters are prose.
            case ERRONEOUS -> fill(tag, PROSE);
            case PARAM -> list(((ParamTree) tag).getDescription(), false);
            case RETURN -> list(((ReturnTree) tag).getDescription(), false);
            case DEPRECATED -> list(((DeprecatedTree) tag).getBody(), false);
            case SERIAL_DATA -> list(((SerialDataTree) tag).getDescription(), false);
            case SERIAL -> {
                List<? extends DocTree> description = ((SerialTree) tag).getDescription();
                String said = description.stream().map(DocTree::toString).collect(Collectors.joining()).strip();
                if (!said.equals("include") && !said.equals("exclude")) {
                    list(description, false);
                }
            }
            case THROWS, EXCEPTION -> list(((ThrowsTree) tag).getDescription(), false);
            case PROVIDES -> list(((ProvidesTree) tag).getDescription(), false);
            case USES -> list(((UsesTree) tag).getDescription(), false);
            case SERIAL_FIELD -> list(((SerialFieldTree) tag).getDescription(), false);
            case UNKNOWN_BLOCK_TAG -> {
                UnknownBlockTagTree unknown = (UnknownBlockTagTree) tag;
                list(unknown.getContent(), false);
                String name = unknown.getTagName();
                if (!name.equals("apiNote") && !name.equals("implSpec") && !name.equals("implNote")) {
                    // The first line of any other tag is markup.
                    int from = start(tag);
                    int newline = text.indexOf('\n', from);
                    fill(from, newline < 0 ? text.length() : newline, MARKUP);
                }
            }
            default -> {}
        }
    }

    private void read() {
        list(doc.getFullBody(), false);
        for (DocTree tag : doc.getBlockTags()) {
            block(tag);
        }
    }

    // Returns the first and the last source offset of the doc comment, or null for a comment with no content.
    private int[] extent() {
        int low = Integer.MAX_VALUE, high = -1;
        List<DocTree> all = new ArrayList<>(doc.getFullBody());
        all.addAll(doc.getBlockTags());
        for (DocTree tree : all) {
            int from = start(tree), to = end(tree);
            if (from >= 0 && to >= 0) {
                low = Math.min(low, from);
                high = Math.max(high, to);
            }
        }
        if (high < 0) {
            return null;
        }
        int open = text.lastIndexOf("/**", low - 1);
        int close = text.indexOf("*/", high);
        return open < 0 || close < 0 ? null : new int[] {open, close + 2};
    }

    private static int columns(String line, int upTo) {
        return line.codePointCount(0, upTo) + 1;
    }

    private void print(String path, int[] extent, StringBuilder out) {
        int firstLine = 1;
        for (int i = 0; i < extent[0]; i++) {
            if (text.charAt(i) == '\n') {
                firstLine++;
            }
        }
        int offset = text.lastIndexOf('\n', extent[0] - 1) + 1;
        int number = firstLine;
        while (offset < extent[1]) {
            int lineEnd = text.indexOf('\n', offset);
            if (lineEnd < 0) {
                lineEnd = text.length();
            }
            int from = offset;
            int to = Math.min(lineEnd, extent[1]);
            if (from <= extent[0]) {
                from = extent[0] + 3;
            } else {
                while (from < to && Character.isWhitespace(text.charAt(from))) {
                    from++;
                }
                while (from < to && text.charAt(from) == '*') {
                    from++;
                }
            }
            if (to >= extent[1]) {
                to = extent[1] - 2;
                while (to > from && text.charAt(to - 1) == '*') {
                    to--;
                }
            }
            row(path, number, from, to, offset, out);
            number++;
            offset = lineEnd + 1;
        }
    }

    private void row(String path, int number, int from, int to, int lineStart, StringBuilder out) {
        boolean prose = false, code = false;
        int first = -1, firstProse = -1, lastText = -1;
        for (int i = from; i < to; i++) {
            if (Character.isWhitespace(text.charAt(i))) {
                continue;
            }
            byte role = roles[i] == NONE ? MARKUP : roles[i];
            if (role == NEUTRAL) {
                lastText = i + 1;
                continue;
            }
            if (first < 0) {
                first = i;
            }
            lastText = i + 1;
            if (role == PROSE) {
                prose = true;
                if (firstProse < 0) {
                    firstProse = i;
                }
            } else if (role == CODE) {
                code = true;
            }
        }
        if (lastText < 0) {
            boolean any = false;
            for (int i = from; i < to; i++) {
                any |= !Character.isWhitespace(text.charAt(i));
            }
            if (!any) {
                return;
            }
        }
        String role = prose ? "prose" : code ? "code" : "markup";
        String start = null;
        if (prose && first >= 0 && roles[first] != PROSE) {
            start = String.valueOf(columns(text.substring(lineStart), firstProse - lineStart));
        }
        if (prose) {
            for (int[] heading : headings) {
                int begin = from;
                while (begin < to && Character.isWhitespace(text.charAt(begin))) {
                    begin++;
                }
                int stop = to;
                while (stop > begin && Character.isWhitespace(text.charAt(stop - 1))) {
                    stop--;
                }
                if (heading[0] == begin && heading[1] == stop) {
                    start = null;
                }
            }
        }
        out.append("{\"path\": ").append(quote(path)).append(", \"line\": ").append(number).append(", \"role\": \"")
                .append(role).append('"');
        if (start != null) {
            out.append(", \"start\": ").append(start);
        }
        out.append("}\n");
    }

    private static String quote(String value) {
        StringBuilder out = new StringBuilder("\"");
        for (char ch : value.toCharArray()) {
            switch (ch) {
                case '"' -> out.append("\\\"");
                case '\\' -> out.append("\\\\");
                default -> out.append(ch < 0x20 ? String.format("\\u%04x", (int) ch) : String.valueOf(ch));
            }
        }
        return out.append('"').toString();
    }

    private static final class Walk extends TreePathScanner<Void, Void> {
        private final DocTrees trees;
        private final CompilationUnitTree unit;
        private final String path;
        private final String text;
        private final StringBuilder out;
        // Two declarations can share one comment, as a field list does, and the helper prints it once.
        private final Set<Integer> seen = new HashSet<>();

        Walk(DocTrees trees, CompilationUnitTree unit, String path, String text, StringBuilder out) {
            this.trees = trees;
            this.unit = unit;
            this.path = path;
            this.text = text;
            this.out = out;
        }

        private void doc() {
            DocCommentTree doc = trees.getDocCommentTree(getCurrentPath());
            if (doc == null) {
                return;
            }
            DocRoles roles = new DocRoles(unit, doc, trees.getSourcePositions(), text);
            roles.read();
            int[] extent = roles.extent();
            if (extent != null && seen.add(extent[0])) {
                roles.print(path, extent, out);
            }
        }

        @Override
        public Void visitCompilationUnit(CompilationUnitTree tree, Void unused) {
            doc();
            return super.visitCompilationUnit(tree, unused);
        }

        @Override
        public Void visitClass(ClassTree tree, Void unused) {
            doc();
            return super.visitClass(tree, unused);
        }

        @Override
        public Void visitMethod(MethodTree tree, Void unused) {
            doc();
            return null;
        }

        @Override
        public Void visitVariable(VariableTree tree, Void unused) {
            doc();
            return null;
        }

        @Override
        public Void visitModule(ModuleTree tree, Void unused) {
            doc();
            return null;
        }
    }

    public static void main(String[] args) throws IOException {
        JavaCompiler compiler = ToolProvider.getSystemJavaCompiler();
        List<Path> files = new ArrayList<>();
        for (String root : args) {
            try (Stream<Path> walk = Files.walk(Path.of(root))) {
                walk.filter(path -> path.toString().endsWith(".java") && Files.isRegularFile(path)).sorted().forEach(files::add);
            }
        }
        StringBuilder out = new StringBuilder();
        int batch = 200;
        for (int at = 0; at < files.size(); at += batch) {
            List<Path> part = files.subList(at, Math.min(files.size(), at + batch));
            try (StandardJavaFileManager manager = compiler.getStandardFileManager(null, null, StandardCharsets.UTF_8)) {
                JavacTask task = (JavacTask) compiler.getTask(null, manager, diagnostic -> {},
                        List.of("-proc:none", "-XDfind=none"), null, manager.getJavaFileObjectsFromPaths(part));
                DocTrees trees = DocTrees.instance(task);
                for (CompilationUnitTree unit : task.parse()) {
                    Path file = Path.of(unit.getSourceFile().toUri());
                    String text = unit.getSourceFile().getCharContent(true).toString();
                    String shown = Path.of("").toAbsolutePath().relativize(file.toAbsolutePath()).toString();
                    new Walk(trees, unit, shown, text, out).scan(unit, null);
                }
            }
            System.out.print(out);
            out.setLength(0);
        }
    }
}
