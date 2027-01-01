import com.sun.source.tree.*; import com.sun.source.util.*; import javax.lang.model.element.*; import javax.tools.*; import java.util.*; import java.util.stream.*; import java.nio.file.*; import java.io.*;
/** Judge DIR OUT ERR: for each call of each source, the file and line of the declaration that javac binds it to. One javac for each program. */
public class Judge {
  static Path root; static JavaCompiler c = ToolProvider.getSystemJavaCompiler();
  public static void main(String[] a) throws Exception {
    root = Path.of(a[0]); Map<String, List<Path>> all; try (var s = Files.walk(root)) { all = s.filter(p -> p.toString().endsWith(".java")).sorted().collect(Collectors.groupingBy(p -> root.relativize(p).getName(0).toString().replaceAll("\\D", ""), TreeMap::new, Collectors.toList())); }
    var found = all.values().parallelStream().map(Judge::one).toList();
    try (var out = new PrintWriter(new BufferedWriter(new FileWriter(a[1]))); var err = new PrintWriter(new FileWriter(a[2]))) { for (var it : found) { out.print(it[0]); err.print(it[1]); } }
  }
  static String[] one(List<Path> files) {
    var all = new String[1][]; var t = new Thread(null, () -> { try { all[0] = read(files); } catch (Throwable e) { all[0] = new String[] { "", root.relativize(files.get(0)) + " 0 crash\n" }; } }, "j", 1L << 28); t.start();
    try { t.join(); } catch (InterruptedException e) { } return all[0];
  }
  static String[] read(List<Path> files) throws Exception {
    var d = new DiagnosticCollector<JavaFileObject>(); var fm = c.getStandardFileManager(null, null, null); var so = new StringWriter(); var se = new StringWriter(); var out = new PrintWriter(so); var err = new PrintWriter(se);
    var t = (JavacTask) c.getTask(null, fm, d, List.of("-proc:none", "-Xlint:none", "-Xmaxerrs", "100000000", "-XDshould-stop.ifError=ATTR", "--release", System.getenv().getOrDefault("REL", "21")), null, fm.getJavaFileObjectsFromPaths(files));
    var units = new ArrayList<CompilationUnitTree>(); t.parse().forEach(units::add); t.analyze(); var trees = Trees.instance(t); var pos = trees.getSourcePositions();
      for (var e : d.getDiagnostics()) if (e.getKind() == Diagnostic.Kind.ERROR) err.println((e.getSource() == null ? "?" : root.relativize(Path.of(e.getSource().toUri()))) + " " + e.getLineNumber() + " " + e.getMessage(null).lines().findFirst().orElse(""));
      for (var u : units) {
        String src = u.getSourceFile().getCharContent(true).toString(), path = root.relativize(Path.of(u.getSourceFile().toUri())).toString(); var lines = u.getLineMap();
        new TreePathScanner<Void, Void>() {
          void site(Tree n, String name) { long s = pos.getStartPosition(u, n); String at = path + " " + lines.getLineNumber(s) + " " + name + " -> ";
            out.println(at + (n instanceof NewClassTree k && k.getClassBody() != null ? "skip" : text(trees.getElement(getCurrentPath())))); }
          String text(Element e) { if (e == null || !(e instanceof ExecutableElement)) return "?"; if (!(e.getEnclosingElement() instanceof TypeElement c)) return "-";
            Tree m = trees.getTree(e), cl = trees.getTree(c); if (cl == null) return "-"; var tp = trees.getPath(c); if (tp == null) return "local"; var p = tp.getCompilationUnit();
            boolean made = e.getKind() == ElementKind.CONSTRUCTOR && (m == null || t.getElements().getOrigin(e) == javax.lang.model.util.Elements.Origin.MANDATED);
            return m == null && !made ? "generated" : root.relativize(Path.of(p.getSourceFile().toUri())) + ":" + p.getLineMap().getLineNumber(pos.getStartPosition(p, made ? cl : m)); }
          public Void visitMethodInvocation(MethodInvocationTree n, Void v) { String s = n.getMethodSelect().toString(); s = s.substring(s.lastIndexOf('.') + 1); int p = (int) pos.getStartPosition(u, n); if (!(s.equals("super") && (pos.getEndPosition(u, n) <= p || !src.startsWith("super", p)))) site(n, s); return super.visitMethodInvocation(n, v); }
          public Void visitNewClass(NewClassTree n, Void v) { String s = n.getIdentifier().toString().replaceAll("<.*", ""); site(n, s.substring(s.lastIndexOf('.') + 1)); return super.visitNewClass(n, v); }
          public Void visitMemberReference(MemberReferenceTree n, Void v) { site(n, "::"); return super.visitMemberReference(n, v); }
        }.scan(u, null);
      }
    return new String[] { so.toString(), se.toString() };
  }
}
